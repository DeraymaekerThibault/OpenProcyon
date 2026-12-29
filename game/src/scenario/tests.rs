use super::*;

mod ambient_tests {
    use super::ambient_effect as a;
    #[test]
    fn ambient_points_play_the_effect_their_world_object_names() {
        assert_eq!(a("PlayEffect", "FireOnShip"), Some("FireOnShip"));
        assert_eq!(a("PlayEffect", "volcanoSparks"), Some("volcanoSparks"));
        assert_eq!(a("VolcanoSmoke", ""), Some("VolcanoSmoke"));
        assert_eq!(a("PlayEffect", ""), None, "older imports name none");
    }
}

mod refusal_tests {
    use super::skirmish_refusal;
    #[test]
    fn a_map_without_players_is_refused_with_a_message_not_a_panic() {
        assert!(skirmish_refusal("m", &serde_json::json!({"players": []})).unwrap().contains("map \"m\" has no players"));
        assert!(skirmish_refusal("m", &serde_json::json!({})).is_some(), "no `players` key at all");
        assert_eq!(skirmish_refusal("m", &serde_json::json!({"players": [{"name": "P"}]})), None);
    }
}

mod rule_pass_tests {
    use super::*;
    #[test]
    fn end_rules_are_tested_once_a_second_of_game_time() {
        let mut pass = RulePass::default();
        let ticks: Vec<usize> = (1..=100).filter(|_| pass.due(0.033)).collect();
        // 0.033 s ticks: a pass needs the clock more than 1.0 s past the last one, so every 31st tick (1.023 s).
        assert_eq!(ticks.len(), 3);
        let mut pass = RulePass::default();
        assert!(!pass.due(0.5) && !pass.due(0.5), "exactly one second is not more than one second");
        assert!(pass.due(0.01));
        assert!(!pass.due(0.5) && pass.due(0.51));
    }
}

mod end_line_tests {
    use super::*;
    #[test]
    fn game_won_for_the_winners_lost_for_the_rest_unless_the_rule_names_a_message() {
        assert_eq!(end_line_id(Outcome::Playing, None), None);
        assert_eq!(end_line_id(Outcome::Victory, None).as_deref(), Some("IDGS_TPINGAMEMESSAGE_GAME_WON"));
        assert_eq!(end_line_id(Outcome::Defeat, None).as_deref(), Some("IDGS_TPINGAMEMESSAGE_GAME_LOST"));
        // Border Dispute's no-human-ships rule: allies won (summary VICTORY!) but the rule's message is "Game Lost" for everyone.
        assert_eq!(end_line_id(Outcome::Victory, Some("IDGS_TPINGAMEMESSAGE_GAME_LOST")).as_deref(), Some("IDGS_TPINGAMEMESSAGE_GAME_LOST"));
    }

    /// The next battle does not inherit the last one's end line or message (a won battle's "Game Won!  Exiting..." showed over the next).
    #[test]
    fn a_new_battle_starts_without_the_last_battles_end_line_or_message() {
        let mut world = World::new();
        world.insert_resource(Outcome::Victory);
        world.insert_resource(EndLine(end_line_id(Outcome::Victory, None)));
        world.insert_resource(EndMessage(Some("IDGS_TPINGAMEMESSAGE_GAME_WON".into())));
        start_undecided(&mut world.commands());
        world.flush();
        assert_eq!(*world.resource::<Outcome>(), Outcome::Playing);
        assert_eq!(world.resource::<EndLine>().0, None);
        assert_eq!(world.resource::<EndMessage>().0, None);
    }
}

mod rotation_tests {
    use crate::scenario::Race::*;
    #[test]
    fn base_owners_are_read_from_their_names() {
        for (name, race) in [
            ("navybase", Navy),
            ("Piratebase", Pirate),
            ("proc base", Procyon),
            ("pirate base", Pirate),
            ("navy port", Navy),
            ("Base_Grant", Navy),
            ("Base_Procyon2", Procyon),
            ("Base_PirateMP_3", Pirate),
        ] {
            assert_eq!(super::faction(name), Some(race), "{name}");
        }
        assert_eq!(super::faction("asteroids"), None);
    }
    use super::*;
    #[test]
    #[ignore = "needs imported assets"]
    fn all_mission_two_base_docks_meet_the_authored_flight_plane() {
        let map: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join("maps/mission02/map.json")).unwrap()).unwrap();
        let (docks, scenery) = (crate::docking::load_docks(), load_scenery());
        for kind in ["Base_AbandonedCamp", "Base_SmugglersCamp", "Base_Safetytown"] {
            let object = map["objects"].as_array().unwrap().iter().find(|o| o["type"] == kind).unwrap();
            let tf = scenery_transform(object, game_rotation(&object["rot"]), &scenery);
            for point in &crate::docking::dockable_for(&docks, kind).unwrap().points {
                assert!(tf.transform_point(point.pos).y.abs() < 0.01, "{kind}: all its docks must be reachable at flight height");
            }
        }
        let custom = serde_json::json!({"pos": [1, 2, 3]});
        assert_eq!(scenery_transform(&custom, Quat::IDENTITY, &scenery).translation, crate::game_to_bevy(&custom["pos"]));
    }

    #[test]
    fn scenery_sits_by_its_scene_origin_turned_with_it_and_a_map_may_override_it() {
        let scenery = serde_json::json!({"Island_Test": {"scene_origin": [4, -2, 9]}});
        let mut object = serde_json::json!({"type": "Island_Test", "pos": [10, 20, 30]});
        let rotation = Quat::from_rotation_y(0.7);
        let tf = scenery_transform(&object, rotation, &scenery);
        assert_eq!(tf.rotation, rotation);
        // the scene origin is the model point at `pos`
        assert!((tf.transform_point(game_to_bevy(&serde_json::json!([4, -2, 9]))) - game_to_bevy(&object["pos"])).length() < 1e-4);
        object["scene_origin"] = serde_json::json!([1, 2, 3]);
        assert_eq!(scenery_transform(&object, rotation, &scenery).translation, game_to_bevy(&object["pos"]) - rotation * Vec3::new(1.0, 3.0, -2.0));
        let other = serde_json::json!({"type": "Island_Other", "pos": [10, 20, 30]});
        assert_eq!(scenery_transform(&other, rotation, &scenery).translation, game_to_bevy(&other["pos"]), "no origin: the model's own");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn every_shipped_base_docks_near_the_flight_plane_by_its_scene_root() {
        // The root rule puts the first dock of every dockable base within a few units of the map's altitude (on most exactly on it;
        // Pirate Stockade 2.5 below, Montgomery 1.4); the old rule forced it there.
        let (docks, scenery) = (crate::docking::load_docks(), load_scenery());
        let mut checked = std::collections::HashSet::new();
        for entry in std::fs::read_dir(crate::assets_dir().join("maps")).unwrap().flatten() {
            let Ok(bytes) = std::fs::read(entry.path().join("map.json")) else { continue };
            let map: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            for object in map["objects"].as_array().into_iter().flatten() {
                let kind = object["type"].as_str().unwrap_or_default();
                let Some(dock) = crate::docking::dockable_for(&docks, kind) else { continue };
                let tf = scenery_transform(object, game_rotation(&object["rot"]), &scenery);
                let off = tf.transform_point(dock.points[0].pos).y - game_to_bevy(&object["pos"]).y;
                assert!(off.abs() < 3.0, "{kind}: first dock {off:.2} off the flight plane in {}", entry.path().display());
                checked.insert(kind.to_owned());
            }
        }
        assert!(checked.len() >= 20, "must cover the base catalogue, not only Mission 2");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn mission_four_mega_island_sits_by_its_scene_root() {
        // Island_Mega_01 is placed at altitude 80 and its root node's pivot is 57 up: it sits at 23, where the RLS Yorkshire is
        // run aground on it.
        let map: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join("maps/mission04/map.json")).unwrap()).unwrap();
        let island = map["objects"].as_array().unwrap().iter().find(|o| o["type"] == "Island_Mega_01").unwrap();
        let tf = scenery_transform(island, game_rotation(&island["rot"]), &load_scenery());
        assert!((tf.translation.y - 23.0).abs() < 0.01, "{}", tf.translation);
        // the stuck point the mission teleports the RLS Yorkshire to is inside the island's collision: ground above and below it
        let shapes = <crate::collision::Shapes as bevy::ecs::world::FromWorld>::from_world(&mut World::new());
        let body = shapes.obstacle("Island_Mega_01", &tf).unwrap();
        let mission: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join("maps/mission04/mission.json")).unwrap()).unwrap();
        let at = game_to_bevy(&mission["environment"]["point_sets"]["stuck point"][0]["pos"]);
        let (up, down) = (at + Vec3::Y * 300.0, at - Vec3::Y * 300.0);
        let top = body.segment_hit(up, at).map(|t| up.y - 300.0 * t);
        let bottom = body.segment_hit(down, at).map(|t| down.y + 300.0 * t);
        assert!(top.is_some_and(|y| y > at.y) && bottom.is_some_and(|y| y < at.y), "the stuck point at {at} is not in the island: ground at {top:?} above, {bottom:?} below");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn border_dispute_central_island_hangs_by_its_layer_offset_only() {
        // Island_Large01's mesh layer already sits 29.25 below the object (scene position minus pivot) and its dock comes
        // down with it to the flight plane; its root sits at the scene's origin.
        let map: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join("maps/border_dispute/map.json")).unwrap()).unwrap();
        let island = map["objects"].as_array().unwrap().iter().find(|o| o["type"] == "Island_Large01").unwrap();
        assert!(scenery_transform(island, game_rotation(&island["rot"]), &load_scenery()).translation.y.abs() < 0.05);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn skirmish_bases_and_tenders_are_dockable() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<AudioSource>()
            .init_asset::<crate::fx::EffectMaterial>()
            .insert_resource(crate::testutil::lib())
            .init_resource::<fx::FxLib>()
            .init_resource::<collision::Shapes>()
            .init_resource::<data::AsteroidDefs>()
            .init_resource::<ship::Fleets>()
            .init_resource::<crate::combat::ArmedBank>()
            .insert_resource(Orbit { yaw: 0.0, pitch: 0.0, dist: 60.0, focus: None })
            .insert_resource(Config { player: "Ship_Navy_Tender".into(), enemies: vec!["Ship_Navy_Cutter".into()], map: Some("red_rover".into()), speed: 1.0, ..default() });
        app.world_mut()
            .run_system_once(|mut c: Commands, a: Res<AssetServer>, l: Res<Library>, f: Res<fx::FxLib>, s: Res<collision::Shapes>, r: Res<data::AsteroidDefs>, cfg: Res<Config>| {
                spawn_scenario(&mut c, &a, &l, &f, &s, &r, &cfg)
            })
            .unwrap();
        let w = app.world_mut();
        let ships = w.query_filtered::<&crate::docking::Dockable, With<Ship>>().iter(w).filter(|d| d.enabled).count();
        let scenery = w.query_filtered::<&crate::docking::Dockable, Without<Ship>>().iter(w).filter(|d| d.enabled).count();
        assert_eq!(ships, 1, "the player's tender");
        assert_eq!(scenery, 2, "red_rover's Montgomery and pirate bases");
        assert_eq!(w.get_resource::<crate::scenario::Battle>(), Some(&crate::scenario::Battle { campaign: false }), "a skirmish map is no campaign map");
    }

    /// A battle spawned from `cfg` as `enter_battle` spawns it, the commands applied.
    fn battle(lib: Library, cfg: Config) -> App {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<AudioSource>()
            .init_asset::<crate::fx::EffectMaterial>()
            .insert_resource(lib)
            .init_resource::<fx::FxLib>()
            .init_resource::<collision::Shapes>()
            .init_resource::<data::AsteroidDefs>()
            .init_resource::<ship::Fleets>()
            .init_resource::<crate::combat::ArmedBank>()
            .init_resource::<State<crate::menu::Screen>>()
            .init_resource::<NextState<crate::menu::Screen>>()
            .insert_resource(Orbit { yaw: 0.0, pitch: 0.0, dist: 60.0, focus: None })
            .insert_resource(Config { speed: 1.0, ..cfg });
        app.world_mut()
            .run_system_once(|mut c: Commands, a: Res<AssetServer>, l: Res<Library>, f: Res<fx::FxLib>, s: Res<collision::Shapes>, r: Res<data::AsteroidDefs>, cfg: Res<Config>| {
                spawn_scenario(&mut c, &a, &l, &f, &s, &r, &cfg)
            })
            .unwrap();
        app
    }

    /// Each ship's world object id, Boardable flag and skill, generic crew, and whether it is a command ship.
    fn placed_ships(w: &mut World) -> Vec<(i64, bool, crate::boarding::Skill, Option<crate::boarding::Skill>, bool)> {
        w.query::<(&crate::campaign::MissionShip, &crate::boarding::Boardable, &crate::crew_arms::CrewArms, Has<crate::commands::Commander>)>()
            .iter(w)
            .map(|(m, b, r, c)| (m.id, b.on, b.skill, r.generic, c))
            .collect()
    }

    /// #939: a skirmish map's Setup Ship applies as in a mission. Iron War's script makes no ship boardable and gives the Ironclad an
    /// Elite crew; the human's ships keep the crew of their posts.
    #[test]
    #[ignore = "needs imported assets"]
    fn iron_war_from_the_lobby_takes_its_setup_ships() {
        let lib = crate::testutil::lib();
        let mut sk = crate::menu::tests::skirmish("iron_war");
        crate::menu::LobbyScenario::parse("map=iron_war;slots=human,computer,computer").unwrap().apply(&mut sk, &lib).unwrap();
        let groups = sk.plan(&lib);
        assert_eq!(groups.len(), 3, "Navy 1, Navy 2 and the Ironclad play");
        let mut app = battle(lib, Config { map: Some("iron_war".into()), groups, ..default() });
        let ships = placed_ships(app.world_mut());
        assert_eq!(ships.len(), 6, "{ships:?}");
        assert!(ships.iter().all(|s| !s.1), "Setup Ship 'Boardable: FALSE' on every ship: {ships:?}");
        let ironclad = ships.iter().find(|s| s.0 == 1).unwrap();
        assert_eq!((ironclad.2, ironclad.3), (crate::boarding::Skill::Elite, Some(crate::boarding::Skill::Elite)), "the Ironclad's crew is Elite");
        // The human's command ship (RLS Star Finder, Elite in the script) keeps the crew of its posts, not the script's skill.
        let ours = ships.iter().find(|s| s.4).unwrap();
        assert_eq!((ours.0, ours.2, ours.3), (22, crate::boarding::Skill::Average, None));
    }

    /// #939 step 9: `--map` on a historical map places the map's own fleets, as the lobby launches it (the command-line fleets would
    /// leave out the fleets its end rules name), with their Setup Ships; an open map takes the command-line fleets.
    #[test]
    #[ignore = "needs imported assets"]
    fn a_historical_map_from_the_command_line_places_its_own_fleets() {
        let cutters = |map: &str| Config { map: Some(map.into()), player: "Ship_Navy_Cutter".into(), enemies: vec!["Ship_Navy_Cutter".into()], ..default() };
        let mut app = battle(crate::testutil::lib(), cutters("iron_war"));
        let w = app.world_mut();
        let ships = placed_ships(w);
        let mut ids: Vec<i64> = ships.iter().map(|s| s.0).collect();
        ids.sort();
        let mut placed: Vec<i64> = crate::data::map_json("iron_war").unwrap()["ships"].as_array().unwrap().iter().filter_map(|s| s["id"].as_i64()).collect();
        placed.sort();
        assert_eq!(ids, placed, "every ship is one the map placed: {ships:?}");
        assert!(ships.iter().all(|s| !s.1), "with their Setup Ships");
        assert_eq!(ships.iter().filter(|s| s.4).count(), 1, "one command ship, the human's");
        let mut app = battle(crate::testutil::lib(), cutters("red_rover"));
        let w = app.world_mut();
        assert!(placed_ships(w).iter().all(|s| s.0 == -1), "an open map takes the command-line fleets");
    }

    /// #939 step 9: one base rule on every map. Mission 5's Waystation Grant and pirate base have no Setup Island: each is a rules unit
    /// (the opening dock rule waits for Grant; the mission is won by destroying the pirate base's mission section, so it needs its guns
    /// and hit points), of the map object's player (none here: NO PLAYER until 'Set Player Owners & AI'), boardable but with no combat
    /// strength, and firing with no gunnery error (F 0, #955), as a skirmish base without one.
    #[test]
    #[ignore = "needs imported assets"]
    fn a_base_without_a_setup_island_is_the_same_rules_unit_on_every_map() {
        let mut app = battle(crate::testutil::lib(), Config { map: Some("mission05".into()), ..default() });
        let w = app.world_mut();
        let bases: Vec<(String, crate::campaign::MissionBase, Option<i32>, Option<crate::combat::IslandGunnery>, bool)> =
            w.query::<(
                &data::crew_nodes::SceneryType,
                &crate::campaign::MissionBase,
                Option<&crate::boarding::Boardable>,
                Option<&crate::combat::IslandGunnery>,
                Has<crate::combat::Health>,
            )>()
            .iter(w)
            .map(|(t, b, board, g, h)| (t.0.clone(), *b, board.map(|b| b.strength.defend), g.copied(), h))
            .collect();
        let grant = bases.iter().find(|b| b.0 == "Base_Grant").expect("Base_Grant is a MissionBase");
        let pirate = bases.iter().find(|b| b.0 == "Base_Pirate").expect("Base_Pirate is a MissionBase");
        let mission = crate::rules::BattleScript::load_id("mission05");
        let table = w.resource::<crate::alliance::Alliances>();
        let mut player = grant.1.unit(Entity::PLACEHOLDER, &Transform::default(), 0.0, table);
        (player.primary, player.owner, player.id) = (true, mission.script.player().into(), -2);
        let e = w
            .query_filtered::<Entity, With<crate::campaign::MissionBase>>()
            .iter(w)
            .find(|e| w.get::<data::crew_nodes::SceneryType>(*e).is_some_and(|t| t.0 == "Base_Grant"))
            .unwrap();
        let mut units = vec![player, grant.1.unit(e, &Transform::default(), 0.0, w.resource::<crate::alliance::Alliances>())];
        mission.script.tag(&mut units);
        assert!(mission.script.dock_targets(&units).contains(&e), "the opening dock rule waits for Grant");
        assert!(pirate.4, "the pirate base has its hit points");
        assert_eq!(pirate.1.side, crate::alliance::NEUTRAL, "no owner until 'Set Player Owners & AI'");
        let unset = crate::scenario::setup::IslandSetup::UNSET.gunnery;
        assert_eq!((pirate.2, pirate.3), (Some(0), Some(unset)), "no Setup Island: no part in boarding, no gunnery error (F 0)");
    }

    /// Mission 11's pirate asteroids are island objects with guns and hit points (read from the original's data), owned by their own player.
    #[test]
    #[ignore = "needs imported assets"]
    fn mission_11_armed_asteroids_become_armed_bases_owned_by_the_armed_asteroids_player() {
        let mut app = battle(crate::testutil::lib(), Config { map: Some("mission11".into()), ..default() });
        let w = app.world_mut();
        let side = w.resource::<crate::alliance::Alliances>().side_of("Armed Asteroids");
        let rocks: Vec<(Side, bool)> = w
            .query::<(&data::crew_nodes::SceneryType, &crate::campaign::MissionBase, Has<crate::combat::ArmedBase>, Has<crate::combat::Health>)>()
            .iter(w)
            .filter(|(t, ..)| t.0.ends_with("_Armed"))
            .map(|(_, b, a, h)| (b.side, a && h))
            .collect();
        assert_eq!(rocks.len(), 32);
        assert!(rocks.iter().all(|r| Some(r.0) == side && r.1), "{rocks:?}");
    }

    /// A skirmish fleet starts with its map slot's formation type but holds none: no ship follows a slot, so the captain drives them.
    #[test]
    #[ignore = "needs imported assets"]
    fn a_fleet_starts_with_its_formation_selected_and_no_ship_holding_it() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<AudioSource>()
            .init_asset::<crate::fx::EffectMaterial>()
            .insert_resource(crate::testutil::lib())
            .init_resource::<fx::FxLib>()
            .init_resource::<collision::Shapes>()
            .init_resource::<data::AsteroidDefs>()
            .init_resource::<ship::Fleets>()
            .init_resource::<crate::combat::ArmedBank>()
            .insert_resource(Orbit { yaw: 0.0, pitch: 0.0, dist: 60.0, focus: None })
            .insert_resource(Config {
                player: "Ship_Navy_Cutter".into(),
                allies: vec!["Ship_Navy_Cutter".into(), "Ship_Navy_Cutter".into()],
                enemies: vec!["Ship_Navy_Cutter".into()],
                map: Some("red_rover".into()),
                speed: 1.0,
                ..default()
            });
        app.world_mut()
            .run_system_once(|mut c: Commands, a: Res<AssetServer>, l: Res<Library>, f: Res<fx::FxLib>, s: Res<collision::Shapes>, r: Res<data::AsteroidDefs>, cfg: Res<Config>| {
                spawn_scenario(&mut c, &a, &l, &f, &s, &r, &cfg)
            })
            .unwrap();
        let w = app.world_mut();
        let formed = w.resource::<ship::Fleets>().groups.values().filter(|f| f.formation != ship::Formation::None).count();
        assert!(formed > 0, "red_rover gives its fleets Line Abreast");
        let pilots = w.query::<&ship::FleetPilot>().iter(w).count();
        assert!(pilots >= 3, "the fleets have followers: {pilots}");
        assert!(w.query::<&ship::FleetPilot>().iter(w).all(|p| !p.hold), "no ship holds formation at the start");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn native_column_matrix_preserves_every_authored_scenery_axis() {
        for map in ["storm_front", "mission13", "mission03", "basic_tutorial"] {
            let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join(format!("maps/{map}/map.json"))).unwrap()).unwrap();
            for object in doc["objects"].as_array().unwrap() {
                let r = object["rot"].as_array().unwrap();
                let q = game_rotation(&object["rot"]);
                for (axis, i) in [(Vec3::X, 0), (Vec3::NEG_Z, 3), (Vec3::Y, 6)] {
                    let expected = Vec3::new(r[i].as_f64().unwrap() as f32, r[i + 2].as_f64().unwrap() as f32, -r[i + 1].as_f64().unwrap() as f32);
                    assert!((q * axis).distance(expected) < 0.001, "{map}: {} axis {i}", object["type"]);
                }
            }
        }
    }

    /// A won skirmish stays won when the end flow removes the player's ship (it used to flip to DEFEAT two seconds later).
    #[test]
    fn decided_outcome_is_final() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(Outcome::Victory)
            .init_resource::<EndMessage>()
            .init_resource::<EndLine>()
            .init_resource::<EndSummary>()
            .insert_resource(Config { player: "Ship_Navy_Cutter".into(), map: Some("red_rover".into()), speed: 1.0, ..default() });
        app.world_mut().run_system_once(outcome).unwrap(); // no PlayerShip left
        assert!(*app.world().resource::<Outcome>() == Outcome::Victory);
    }
    /// #939 step 8: one end path. A battle's rules end it (a mission's as a skirmish's) on the once-a-second pass: the end line shows
    /// the rule's message (or Game Won / Lost), the Game Summary follows when the rule asks, and the outcome stays decided. Asset-free.
    #[test]
    fn the_rules_end_a_battle_on_the_once_a_second_pass() {
        for (won, summary) in [(true, true), (false, false)] {
            let mut app = App::new();
            let data = serde_json::json!({"rules": []});
            let mut script = crate::rules::Script::new(&data, serde_json::Value::Null);
            let me = script.player().to_string();
            script.ended = Some(crate::rules::Ended {
                winners: if won { vec![me] } else { vec![] },
                loser_message: Some("IDGS_TPINGAMEMESSAGE_GAME_M01_FAILED_GRAD_EXERCISES".into()),
                summary,
                ..default()
            });
            app.init_resource::<Time>().insert_resource(Outcome::Playing).init_resource::<EndMessage>().init_resource::<EndLine>().init_resource::<EndSummary>();
            app.insert_resource(Config { frame: 5, speed: 1.0, ..default() });
            app.insert_resource(script.alliances.clone());
            app.insert_resource(crate::rules::BattleScript { map: "synthetic".into(), script, data, opening: None });
            app.add_systems(Update, outcome);
            let step = |app: &mut App| {
                app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(600));
                app.update();
            };
            step(&mut app);
            assert_eq!(*app.world().resource::<Outcome>(), Outcome::Playing, "not before the first pass");
            step(&mut app);
            assert_eq!(*app.world().resource::<Outcome>(), if won { Outcome::Victory } else { Outcome::Defeat });
            let line = app.world().resource::<EndLine>().0.clone();
            assert_eq!(line.as_deref(), Some(if won { "IDGS_TPINGAMEMESSAGE_GAME_WON" } else { "IDGS_TPINGAMEMESSAGE_GAME_M01_FAILED_GRAD_EXERCISES" }));
            assert_eq!((app.world().resource::<EndSummary>().0, app.world().resource::<Config>().ended), (summary, Some(5)));
        }
    }
}

mod lighting_tests {
    use super::*;
    #[test]
    fn map_light_is_read_in_the_bevy_frame_and_absent_without_the_field() {
        let map = serde_json::json!({"lighting": {"ambient": [0, 0, 0, 1], "roof_direction": [0.0, 1.0, -1.0], "floor": [0.4, 0.45, 0.8, 1.0], "roof": [1.0, 1.0, 1.0, 1.0]}});
        let l = lighting_of(&map).unwrap();
        // game (x starboard, y forward, z up) -> Bevy (x, z, -y): forward-and-down travels toward -y and -z
        assert!((l.direction - Vec3::new(0.0, -1.0, -1.0).normalize()).length() < 1e-5, "{:?}", l.direction);
        assert_eq!(l.ambient, Color::srgb(0.4, 0.45, 0.8));
        assert!(lighting_of(&serde_json::json!({"sky": "x"})).is_none(), "older imports keep the default light");
        assert!(lighting_of(&serde_json::json!({"lighting": {"roof_direction": [0, 0, 0], "floor": [1, 1, 1], "roof": [1, 1, 1]}})).is_none(), "a zero direction is no light");
    }

    #[test]
    fn a_tower_belongs_to_its_map_player_unless_its_setup_names_another() {
        let players = [serde_json::json!({"name": "navy"}), serde_json::json!({"name": "pirate base"})];
        let tower = serde_json::json!({"id": 4, "player": 1});
        assert_eq!(base_owner(&tower, &players, None, true), "pirate base", "the map object's player, played or not");
        assert_eq!(base_owner(&tower, &players, Some("navy"), true), "navy", "a Setup Island's Player wins");
        assert_eq!(base_owner(&serde_json::json!({"id": 5, "player": -1}), &players, None, true), "", "no player: NO PLAYER");
        // A class with `"takes_owner": false` ignores `player` (#927); a Setup Island still names its owner.
        assert_eq!(base_owner(&tower, &players, None, false), "", "takes no owner: NO PLAYER");
        assert_eq!(base_owner(&tower, &players, Some("navy"), false), "navy");
        // Border Dispute's base players are slots nobody plays: with the map's pairs each fights for its own side, hostile to the
        // other team, so the fleets go for it; a tower of NO PLAYER is everyone's ally and never fires.
        let group = |player, side, team| crate::Group { player, side: Side(side), team, ..default() };
        let players = [serde_json::json!({"name": "navy", "team": 0}), serde_json::json!({"name": "pirates", "team": 1}), serde_json::json!({"name": "pirate base", "team": 1})];
        let t = battle_alliances(&[group(0, 0, 0), group(1, 1, 1)], &players, Some(&serde_json::json!([["pirates", "pirate base"]])));
        let base = t.side_or_neutral(&base_owner(&tower, &players, None, true));
        assert!(t.hostile(base, Side(0)) && t.allied(base, Side(1)), "the camp of an unplayed slot: the navy's foe, the pirates' ally");
        assert!(t.allied(t.side_or_neutral(""), Side(0)) && t.allied(t.side_or_neutral(""), Side(1)));
    }
}

mod console_reset_tests {
    use super::*;
    use crate::rules::console::{Cheats, DevView};

    #[test]
    fn a_respawned_scenario_clears_the_cheats_and_a_new_mission_clears_the_developer_view() {
        let mut cheats = Cheats { used: true, god: true };
        let mut dev = DevView { hud_hidden: true, ..Default::default() }; // the field only: the statics are shared by every test
        reset_console_state(&mut cheats, &mut dev, false);
        assert!(!cheats.used && !cheats.god, "restart: points count again and god is off");
        assert!(dev.hud_hidden, "the same mission keeps the developer view");
        cheats.used = true;
        reset_console_state(&mut cheats, &mut dev, true);
        assert!(!cheats.used && !dev.hud_hidden, "next mission: plain view");
    }
}

mod race_tests {
    use crate::scenario::Race::{self, *};
    #[test]
    fn twt_numbers_parse_and_round_trip() {
        for (n, r) in [(0, Navy), (2, Pirate), (3, Procyon), (4, Unchosen)] {
            assert_eq!(Race::from_twt(n), r);
            assert_eq!(u64::from(r.twt()), n);
        }
        assert_eq!(Race::from_twt(1), Unchosen, "numbers the lobby never offers are no fleet type");
        assert_eq!(Race::default(), Unchosen);
    }
    #[test]
    fn class_names_flags_and_texts_follow_the_fleet_type() {
        assert_eq!(Race::PLAYABLE.map(|r| (r.class_name(), r.flag_base())), [(Some("Navy"), 0), (Some("Pirate"), 10), (Some("Procyon"), 20)]);
        assert_eq!((Unchosen.class_name(), Unchosen.fleet_text(), Unchosen.flag_base()), (None, None, 0));
        for r in Race::PLAYABLE {
            assert_eq!(Race::from_class(r.class_name().unwrap()), Some(r));
        }
        assert_eq!((Race::from_class("Civilian"), Race::from_class("")), (None, None));
    }
}

/// #536: one seed gives one sequence, the named streams are independent of the battle stream, and a battle start (`reset_sim`) reseeds,
/// renumbers spawns from 0 and snapshots the difficulty.
#[test]
fn a_battle_start_reseeds_and_renumbers() {
    let draws = |r: &mut combat::SimRng| (0..4).map(|_| r.f()).collect::<Vec<_>>();
    let (mut a, mut b) = (combat::SimRng::new(42), combat::SimRng::new(42));
    assert_eq!(draws(&mut a), draws(&mut b));
    assert_ne!(draws(&mut combat::SimRng::new(43)), draws(&mut combat::SimRng::new(42)));
    let mut c = combat::SimRng::new(42);
    let explore: Vec<f32> = (0..4).map(|_| c.explore.f()).collect();
    assert_eq!(draws(&mut c), draws(&mut combat::SimRng::new(42)), "drawing from a named stream leaves the battle stream alone");
    assert_ne!(explore, draws(&mut combat::SimRng::new(42)));
    // The default seed keeps the battle stream every battle used before seeds were settable.
    assert_eq!(combat::Rng::default().f(), combat::SimRng::default().f());

    #[derive(Component)]
    struct Thing;
    let mut app = App::new();
    number_spawns::<Thing>(&mut app);
    app.init_resource::<combat::SimRng>();
    let spawn = |app: &mut App| app.world_mut().spawn(Thing).id();
    let (x, y) = (spawn(&mut app), spawn(&mut app));
    app.world_mut().flush();
    let index = |app: &App, e| *app.world().get::<SpawnIndex>(e).unwrap();
    assert_eq!((index(&app, x), index(&app, y)), (SpawnIndex(0), SpawnIndex(1)));
    app.world_mut().resource_mut::<combat::SimRng>().f();
    reset_sim(app.world_mut());
    assert_eq!(app.world().resource::<combat::SimRng>().clone_state(), combat::SimRng::new(combat::SimRng::configured_seed()).clone_state());
    let z = spawn(&mut app);
    app.world_mut().flush();
    assert_eq!(index(&app, z), SpawnIndex(0), "numbering starts again at the next battle");
    assert_eq!(*app.world().resource::<Difficulty>(), Difficulty(menu::difficulty()));
}

#[test]
fn in_spawn_order_sorts_by_creation_number_unnumbered_first() {
    let mut world = World::new();
    let (late, early, none) = (world.spawn(SpawnIndex(5)).id(), world.spawn(SpawnIndex(1)).id(), world.spawn_empty().id());
    let mut state = bevy::ecs::system::SystemState::<Query<&SpawnIndex>>::new(&mut world);
    let order = state.get(&world).unwrap();
    assert_eq!(in_spawn_order(&order, [late, early, none], |e| *e), vec![none, early, late]);
}

/// #536: a system that keeps per-entity state in a `Local` learns of a battle start exactly once, and the effect detail is a
/// battle-start snapshot.
#[test]
fn a_battle_start_is_seen_once_per_system_and_snapshots_detail() {
    #[derive(Resource, Default)]
    struct News(Vec<bool>);
    let mut app = App::new();
    app.init_resource::<News>().init_resource::<combat::SimRng>().add_systems(Update, |mut start: BattleStart, mut news: ResMut<News>| news.0.push(start.is_new()));
    reset_sim(app.world_mut());
    app.update();
    app.update();
    reset_sim(app.world_mut());
    app.update();
    app.update();
    assert_eq!(app.world().resource::<News>().0, [true, false, true, false]);
    assert_eq!(*app.world().resource::<fx::DetailScale>(), fx::DetailScale(menu::detail_scale()));
}

/// Every battle start, a restart included, begins with fresh summary counts and without the last battle's lobby roster or nebula
/// state: a restart does not re-enter the Battle screen and a mission sets none of these itself.
#[test]
fn a_battle_start_forgets_the_last_battles_summary_roster_and_nebula_state() {
    let mut world = World::new();
    let mut stats = crate::stats::GameStats::default();
    stats.players.insert("Hero".into(), crate::stats::Line { start: 3, ..default() });
    world.insert_resource(stats);
    world.insert_resource(crate::alliance::Roster::default());
    world.insert_resource(crate::nebula::Storms::from_json(&serde_json::json!([{ "name": "old" }])));
    world.insert_resource(crate::nebula::InNebula([Entity::from_raw_u32(7).unwrap()].into_iter().collect()));
    reset_sim(&mut world);
    assert!(world.resource::<crate::stats::GameStats>().players.is_empty(), "a restart counts the new battle only");
    assert!(!world.contains_resource::<crate::alliance::Roster>(), "a mission after a skirmish shows no player list");
    assert!(!world.contains_resource::<crate::nebula::Storms>(), "a map without a nebula setup keeps none of the last one's");
    assert!(world.resource::<crate::nebula::InNebula>().0.is_empty());
}
