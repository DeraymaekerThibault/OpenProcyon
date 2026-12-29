use super::*;
use crate::scenario::Race;

#[test]
fn difficulty_toggle_cycles_normal_hard_easy() {
    let mut s = Settings::default();
    let mut seen = vec![s.difficulty];
    for _ in 0..3 {
        s.step(Setting::Difficulty);
        seen.push(s.difficulty);
    }
    assert_eq!(seen, [1, 2, 0, 1]);
}

#[test]
fn vsync_and_anti_aliasing_step_show_and_restore() {
    let mut s = Settings::default();
    assert_eq!((s.vsync, s.aa), (true, 1), "defaults: vsync on, SMAA (the engine's look before the option)");
    s.step(Setting::Vsync);
    s.step(Setting::AntiAlias);
    assert_eq!((s.vsync, s.aa), (false, 2));
    let shown = |s: &Settings, k| s.rows(true).into_iter().find(|r| r.0 == k).unwrap().2;
    assert_eq!((shown(&s, Setting::Vsync), shown(&s, Setting::AntiAlias)), ("Off".into(), "MSAA 4x".into()));
    s.step(Setting::AntiAlias);
    assert_eq!(s.aa, 0, "wraps to off");
    s.step(Setting::RestoreDisplay);
    assert_eq!((s.vsync, s.aa), (true, 1));
}

#[test]
#[ignore = "needs imported assets"]
fn auto_assign_fills_the_fleet_within_the_points() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("red_rover");
    sk.slots[0].race = Race::Navy;
    sk.fleet_size = 5;
    apply(&mut sk, &lib, &Action::AutoAssign);
    let fleet = &sk.human().unwrap().fleet;
    assert!(!fleet.is_empty() && fleet.len() <= 5);
    assert!(sk.points_left(&lib) >= 0, "never overspends");
    let navy = offered(&lib, Race::Navy);
    assert_eq!(lib.classes[navy[0]].name, "Ship_Navy_StarHammer", "the original lists the StarHammer first");
}

#[test]
#[ignore = "needs imported assets"]
fn frigate_stats_match_the_original_fleet_screen() {
    let lib = crate::testutil::lib();
    let st = ship_stats(&lib, lib.index("Ship_Navy_Frigate"));
    assert_eq!(st, ShipStats { hit_points: 3150, max_speed_kmh: 21, turning: "IDGS_TPFRONTENDTEXT_TURNINGRATE_AVERAGE", crew: 23, heavy: 6, medium: 6, light: 9, points: 131 });
}

#[test]
#[ignore = "needs imported assets"]
fn fleet_spends_victory_points() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("red_rover");
    sk.slots[0].race = Race::Navy;
    sk.ship_pick = offered(&lib, Race::Navy).iter().position(|&c| lib.classes[c].name == "Ship_Navy_Frigate").unwrap();
    sk.fleet_size = 5;
    assert_eq!(sk.points_left(&lib), 300);
    apply(&mut sk, &lib, &Action::AddShip);
    assert_eq!(sk.points_left(&lib), 169, "the original shows 169 after adding a frigate");
    apply(&mut sk, &lib, &Action::AddShip);
    apply(&mut sk, &lib, &Action::AddShip);
    assert_eq!(sk.human().unwrap().fleet.len(), 2, "a third frigate would overspend 300 points");
}

#[test]
#[ignore = "needs imported assets"]
fn map_info_opens_and_closes_the_lobby_dialog() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("ambush");
    apply(&mut sk, &lib, &Action::MapInfo(true));
    assert!(sk.map_info);
    apply(&mut sk, &lib, &Action::MapInfo(false));
    assert!(!sk.map_info);
}

#[test]
#[ignore = "needs imported assets"]
fn skirmish_list_counts_playable_players_like_the_original() {
    let maps = skirmish_maps();
    let get = |id: &str| maps.iter().find(|m| m.0 == id).unwrap_or_else(|| panic!("{id}"));
    // Original 'Historical Maps' list: The Ambush 4, Bayle's Stand 2, Iron War 3, Locusts 4, Storm Front 2, The Maw 3.
    for (id, n) in [("ambush", 4), ("bayles_stand", 2), ("iron_war", 3), ("locusts", 4), ("storm_front", 2), ("the_maw", 3)] {
        assert_eq!((get(id).2, get(id).3), (false, n), "{id}");
    }
    // #939: the list is the maps without the campaign flag: every retail skirmish map, no mission or tutorial (an install with
    // community maps may list more).
    let ids: Vec<&str> = maps.iter().map(|m| m.0.as_str()).collect();
    let retail = [
        "ambush",
        "bayles_stand",
        "border_dispute",
        "convoy_raid",
        "diablo_straight",
        "dragons_nest",
        "iron_war",
        "locusts",
        "mousetrap",
        "red_rover",
        "shadow_dance",
        "storm_front",
        "the_maw",
        "zemyatin",
    ];
    for id in retail {
        assert!(ids.contains(&id), "{id}: {ids:?}");
    }
    assert!(ids.iter().all(|id| !crate::campaign::is_campaign(id) && !id.contains("tutorial")), "{ids:?}");
}

#[test]
fn skirmish_row_lists_every_map_but_campaign_maps_and_missions_and_reads_it_leniently() {
    let map = serde_json::json!({"name": "Duel", "assemble": true, "players": [{"playable": true}, {"playable": false}, {}, {"playable": "yes"}, 7, {"playable": true}]});
    assert_eq!(skirmish_entry("duel".into(), &map, false), Some(("duel".into(), "Duel".into(), true, 2)));
    assert_eq!(skirmish_entry("bare".into(), &serde_json::json!({}), false), Some(("bare".into(), String::new(), false, 0)));
    assert_eq!(skirmish_entry("odd".into(), &serde_json::json!({"name": 5, "assemble": "x", "players": {}}), false), Some(("odd".into(), String::new(), false, 0)));
    assert_eq!(skirmish_entry("odd".into(), &serde_json::json!([1]), false), Some(("odd".into(), String::new(), false, 0)), "not an object: nothing set");
    // #939: the campaign flag filters the list; `skirmish` is no longer read.
    assert_eq!(skirmish_entry("no".into(), &serde_json::json!({"campaign": true}), false), None, "a campaign map");
    assert_eq!(skirmish_entry("no".into(), &serde_json::json!({"campaign": true, "skirmish": true}), false), None, "`skirmish` does not list it");
    assert!(skirmish_entry("yes".into(), &serde_json::json!({"skirmish": false}), false).is_some(), "nor does `skirmish: false` hide one");
    assert!(skirmish_entry("yes".into(), &serde_json::json!({"campaign": "true"}), false).is_some(), "the flag is a JSON boolean");
    assert_eq!(skirmish_entry("no".into(), &serde_json::json!({}), true), None, "a mission (campaign by default)");
    assert_eq!(skirmish_entry("no".into(), &serde_json::json!({"campaign": false}), true), None, "a mission is never a lobby map");
}

#[test]
#[allow(deprecated)] // Interaction, see pointer.rs
fn menu_widgets_play_rollover_once_and_their_own_select_sound() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_message::<crate::audio::Sfx>().add_systems(Update, button_sounds);
    let row = app.world_mut().spawn((Action::PickMap(0), Interaction::None)).id();
    let next = app.world_mut().spawn((Action::Goto(Screen::Lobby), ArrowButton { forward: true }, Interaction::None)).id();
    let heard = |app: &mut App, e: Entity, i: Interaction| -> Vec<String> {
        *app.world_mut().get_mut::<Interaction>(e).unwrap() = i;
        app.update();
        app.world_mut().resource_mut::<Messages<crate::audio::Sfx>>().drain().map(|s| s.name).collect()
    };
    assert_eq!(heard(&mut app, row, Interaction::Hovered), ["FE_List_Rollover"]);
    assert_eq!(heard(&mut app, row, Interaction::Pressed), ["FE_List_Select"]);
    assert!(heard(&mut app, row, Interaction::Hovered).is_empty(), "releasing the press is silent");
    assert_eq!(heard(&mut app, next, Interaction::Pressed), ["FE_Button_Rollover", "FE_Button_Forward_Select"]);
}

#[test]
#[ignore = "needs imported assets"]
fn every_menu_sound_is_a_retail_file() {
    let back = ArrowButton { forward: false };
    let actions = [Action::Quit, Action::PickMap(0), Action::FleetSize(1), Action::Launch, Action::AddShip, Action::DropShip];
    for a in &actions {
        for (arrow, select) in [(None, false), (None, true), (Some(&back), true)] {
            let name = button_sound(a, arrow, select);
            assert!(crate::assets_dir().join(crate::audio::sound(name)).is_file(), "{name}");
        }
    }
}

fn map(id: &str) -> Value {
    crate::data::read_json(&assets_dir().join(format!("maps/{id}/map.json")))
}
pub(crate) fn skirmish(id: &str) -> Skirmish {
    let mut sk = Skirmish {
        map: None,
        slots: vec![],
        maps: vec![(id.into(), id.into(), false, 0)],
        selected: 0,
        historical: false,
        fleet_size: 5,
        draw: 0,
        victory_limit: 300,
        map_doc: Default::default(),
        error: None,
        dropdown: None,
        name_open: false,
        flag_picker: false,
        ship_pick: 0,
        ship_chosen: false,
        view_slot: false,
        fleet_pick: 0,
        slot_scroll: 0,
        seat_names: vec![],
        seat: None,
        map_scroll: 0,
        scroll: 0,
        arms_open: false,
        arms_tab: false,
        map_info: false,
        profile: None,
    };
    sk.load_map();
    sk
}
/// A map with no playable player (or one the lobby cannot read) has no lobby row: Launch is refused with a message, not started.
#[test]
fn a_map_without_playable_players_cannot_launch() {
    let sk = skirmish("no_such_map");
    assert!(sk.slots.is_empty());
    assert_eq!(sk.launch_error(), Some("This map has no playable player."));
}
#[test]
#[ignore = "needs imported assets"]
fn skirmish_ship_names_default_to_the_pool_and_follow_the_pull_down() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    sk.fleet_size = 2;
    sk.choose(Cell::Player(1), Choice::Computer);
    let human = sk.slots.iter().position(|s| s.kind == Kind::Human).unwrap();
    sk.ship_pick = offered(&lib, Race::Navy).iter().position(|&i| lib.classes[i].name == "Ship_Navy_Cutter").unwrap();
    apply(&mut sk, &lib, &Action::AddShip);
    apply(&mut sk, &lib, &Action::AddShip);
    let pool = lib.names["Ship_Navy_Cutter"].clone();
    let names = |sk: &Skirmish| sk.slots[human].ship_names(&lib);
    assert_eq!(names(&sk), vec![Some(pool[0].clone()), Some(pool[1].clone())], "same-hull ships get different default names");
    assert!(!sk.slots[human].name_choices(&lib, 0).contains(&pool[0]), "the pull-down omits the name the ship bears");
    sk.fleet_pick = 1;
    apply(&mut sk, &lib, &Action::NameList(true));
    assert!(sk.name_open);
    apply(&mut sk, &lib, &Action::PickName(pool[5].clone()));
    assert!(!sk.name_open);
    assert_eq!(names(&sk), vec![Some(pool[0].clone()), Some(pool[5].clone())]);
    let plan = sk.plan(&lib);
    let human_group = plan.iter().find(|g| g.human).unwrap();
    assert_eq!(human_group.ships[1].2.as_deref(), Some(pool[5].as_str()), "the chosen name reaches the battle");
    apply(&mut sk, &lib, &Action::DropShip);
    assert_eq!(sk.slots[human].names.len(), 1, "dropping a ship drops its name");
}
#[test]
#[ignore = "needs imported assets"]
fn border_dispute_keeps_the_humans_command_ship() {
    use crate::{Config, Orbit, PlayerShip, Ship, collision, data, fx, ship};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    let lib = crate::testutil::lib();
    let mut sk = skirmish("border_dispute");
    let other = sk.slots.iter().position(|s| s.kind != Kind::Human).unwrap();
    sk.choose(Cell::Player(other), Choice::Computer);
    if sk.open() {
        sk.ship_pick = 0;
        apply(&mut sk, &lib, &Action::AddShip);
    }
    let plan = sk.plan(&lib);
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
        .insert_resource(Config { groups: plan, map: Some("border_dispute".into()), speed: 1.0, ..default() });
    app.world_mut()
        .run_system_once(|mut c: Commands, a: Res<AssetServer>, l: Res<Library>, f: Res<fx::FxLib>, s: Res<collision::Shapes>, r: Res<data::AsteroidDefs>, cfg: Res<Config>| {
            crate::scenario::spawn_scenario(&mut c, &a, &l, &f, &s, &r, &cfg)
        })
        .unwrap();
    let w = app.world_mut();
    let n = w.query_filtered::<&Ship, With<PlayerShip>>().iter(w).count();
    assert_eq!(n, 1, "the human's command ship must stay the player's ship once the scenario has been reconciled");
}
#[test]
#[ignore = "needs imported assets"]
fn skirmish_weapon_choices_follow_fleet_entries_and_survive_launch_planning() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    sk.fleet_size = 3;
    sk.choose(Cell::Player(1), Choice::Computer);
    let human = sk.slots.iter().position(|s| s.kind == Kind::Human).unwrap();
    sk.ship_pick = offered(&lib, Race::Navy).iter().position(|&i| lib.classes[i].name == "Ship_Navy_Cutter").unwrap();
    apply(&mut sk, &lib, &Action::AddShip);
    apply(&mut sk, &lib, &Action::AddShip);
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let bank = class.mounts.iter().find(|m| m.gun == "Gun_CannonBall_Med").unwrap().bank;
    let before = sk.points_left(&lib);
    sk.slots[human].weapons[0].insert(bank, "Gun_Carronade_Med".into());
    let mounts = class.mounts.iter().filter(|m| m.bank == bank).count() as i64;
    let price = |g: &str| i64::from(lib.guns[g].points.unwrap());
    assert_eq!(before - sk.points_left(&lib), (price("Gun_Carronade_Med") - price("Gun_CannonBall_Med")) * mounts, "a refit costs the price difference per gun");
    let plan = sk.plan(&lib);
    let group = plan.iter().find(|g| g.human).unwrap();
    assert_eq!(group.ships[0].0, group.ships[1].0);
    assert_eq!(group.weapons[0][&bank], "Gun_Carronade_Med");
    assert!(group.weapons[1].is_empty(), "duplicate hulls must not share fittings");
    sk.fleet_pick = 0;
    apply(&mut sk, &lib, &Action::OpenArms);
    assert!(sk.arms_open);
    apply(&mut sk, &lib, &Action::DropShip);
    assert_eq!(sk.slots[human].weapons.len(), 1);
    assert!(sk.slots[human].weapons[0].is_empty(), "dropping a ship also drops its fitting");
    sk.slots[human].weapons[0].insert(bank, "Gun_GravCharge_Med".into());
    sk.choose(Cell::Fleet(human), Choice::Fleet(Race::Pirate));
    assert!(sk.slots[human].fleet.is_empty());
    assert!(sk.slots[human].weapons.is_empty());
}

#[test]
#[ignore = "needs imported assets"]
fn historical_map_commands_the_ship_its_rules_mark_primary() {
    // Iron War lists Navy 1's two torpedo boats first, but its Setup Ship rule makes the fast frigate the primary.
    let lib = crate::testutil::lib();
    let navy = &skirmish("iron_war").plan(&lib)[0].ships;
    assert_eq!((navy[0].0.as_str(), navy[0].2.as_deref()), ("Ship_Navy_FastFrigate", Some("RLS Star Finder")));
    assert_eq!(navy.len(), 3);
}

#[test]
#[ignore = "needs imported assets"]
fn historical_map_keeps_preplaced_fleets_and_fixed_fleet_types() {
    let slots = new_slots(&crate::data::MapDoc::from_value(&map("ambush")));
    assert_eq!(slots.iter().map(|s| (s.race, s.team, s.flag)).collect::<Vec<_>>(), [(Race::Navy, 0, 0), (Race::Pirate, 1, 1), (Race::Pirate, 1, 2), (Race::Pirate, 1, 3)]);
    assert!(slots.iter().all(|s| !s.fleet.is_empty() && s.kind != Kind::Closed));
    assert_eq!(slots[0].kind, Kind::Human);
    // Taking a pirate slot makes the other pirates allies and the Navy hostile.
    let lib = crate::testutil::lib();
    let mut sk = skirmish("ambush");
    let navy = &sk.plan(&lib)[0].ships;
    assert_eq!((navy[0].0.as_str(), navy[0].2.as_deref()), ("Ship_Navy_ManOWar", Some("RLS Indefatigable")), "historical ships keep their set names");
    sk.slots[0].kind = Kind::Computer;
    sk.slots[2].kind = Kind::Human;
    let plan = sk.plan(&lib);
    let sides: Vec<_> = plan.iter().map(|g| (g.player, g.side, g.human, !g.ships.is_empty() && g.ships.iter().all(|s| s.1.is_some()))).collect();
    assert_eq!(sides, [(0, crate::Side(1), false, true), (1, crate::Side(2), false, true), (2, crate::Side::Player, true, true), (3, crate::Side(3), false, true)]);
    let table = crate::scenario::battle_alliances(&plan, &[], None);
    let with_us: Vec<bool> = plan.iter().map(|g| table.with_human(g.side)).collect();
    assert_eq!(with_us, [false, true, true, true], "each slot is its own side; the lobby team is allied at launch");
}

/// A historical map can launch with `Race::Unchosen` (`launch_error` asks for a fleet type only on open maps). `plan` then
/// takes the fleet type from the row's name; the flag icon uses that same resolved race.
#[test]
fn a_historical_unchosen_row_uses_the_resolved_race_for_its_flag_icon() {
    let map_doc = crate::data::MapDoc::from_value(&serde_json::json!({
        "assemble": false,
        "players": [
            {"name": "Navy", "playable": true, "race": 0, "team": 0},
            {"name": "Pirates", "playable": true, "race": 4, "team": -1},
            {"name": "Procyon", "playable": true, "race": 4, "team": -1}
        ],
        "ships": [
            {"id": 1, "type": "Ship_Navy_Cutter", "player": 0, "pos": [0, 0, 0]},
            {"id": 2, "type": "Ship_Pirate_Sloop", "player": 1, "pos": [10, 0, 0]},
            {"id": 3, "type": "Ship_Procyon_Frigate", "player": 2, "pos": [20, 0, 0]}
        ]
    }));
    let slot = |player, name: &str, kind, race| Slot { player, name: name.into(), kind, race, team: -1, flag: 0, fleet: vec![], weapons: vec![], names: vec![], crew: vec![] };
    let sk = Skirmish {
        historical: true,
        map_doc,
        slots: vec![slot(0, "Navy", Kind::Human, Race::Navy), slot(1, "Pirates", Kind::Computer, Race::Unchosen), slot(2, "Procyon", Kind::Computer, Race::Unchosen)],
        ..bare_skirmish(false, 0)
    };
    assert_eq!(sk.launch_error(), None, "a historical map launches without a chosen fleet type");
    let lib = crate::combat::Library {
        classes: vec![crate::data::Class::bare("Ship_Navy_Cutter"), crate::data::Class::bare("Ship_Pirate_Sloop"), crate::data::Class::bare("Ship_Procyon_Frigate")],
        guns: default(),
        bullets: default(),
        names: default(),
        clips: default(),
    };
    let plan = sk.plan(&lib);
    assert_eq!(plan.iter().map(|g| (g.race, g.row.as_ref().map(|r| r.1))).collect::<Vec<_>>(), [(Race::Navy, Some(0)), (Race::Pirate, Some(10)), (Race::Procyon, Some(20))]);
}

/// Ambush-like historical rows: three Pirate fleets on one team. Opening flags follow the row index, so the plan carries
/// three different non-zero pirate icons. `--map` uses the same `new_slots` through `placed_fleets`.
#[test]
fn a_historical_map_gives_same_race_fleets_different_opening_flags() {
    let map_doc = crate::data::MapDoc::from_value(&serde_json::json!({
        "assemble": false,
        "players": [
            {"name": "Navy", "playable": true, "race": 0, "team": 0},
            {"name": "Pirate 1", "playable": true, "race": 2, "team": 1},
            {"name": "Pirate 2", "playable": true, "race": 2, "team": 1},
            {"name": "Pirate 3", "playable": true, "race": 2, "team": 1}
        ],
        "ships": [
            {"id": 1, "type": "Ship_Navy_Cutter", "player": 0, "pos": [0, 0, 0]},
            {"id": 2, "type": "Ship_Pirate_Sloop", "player": 1, "pos": [10, 0, 0]},
            {"id": 3, "type": "Ship_Pirate_Sloop", "player": 2, "pos": [20, 0, 0]},
            {"id": 4, "type": "Ship_Pirate_Sloop", "player": 3, "pos": [30, 0, 0]}
        ]
    }));
    let slots = new_slots(&map_doc);
    assert_eq!(slots.iter().map(|s| (s.race, s.flag)).collect::<Vec<_>>(), [(Race::Navy, 0), (Race::Pirate, 1), (Race::Pirate, 2), (Race::Pirate, 3)]);
    let lib = crate::combat::Library {
        classes: vec![crate::data::Class::bare("Ship_Navy_Cutter"), crate::data::Class::bare("Ship_Pirate_Sloop")],
        guns: default(),
        bullets: default(),
        names: default(),
        clips: default(),
    };
    let plan = placed_fleets(&map_doc, &lib).unwrap();
    let flags: Vec<_> = plan.iter().map(|g| g.row.as_ref().map(|r| r.1)).collect();
    assert_eq!(flags, [Some(0), Some(11), Some(12), Some(13)]);
    assert_eq!(flags[1..].iter().copied().collect::<std::collections::BTreeSet<_>>().len(), 3, "three pirate fleets, three flags");
    assert!(flags[1..].iter().all(|f| f.is_some_and(|n| n != 10)), "none of the pirate fleets flies the base pirate flag");
}
#[test]
#[ignore = "needs imported assets"]
fn three_team_historical_map_is_a_three_way_battle() {
    // The Maw: Navy, Procyon and Pirates are three teams; the two computer fleets are hostile to each other as well.
    let lib = crate::testutil::lib();
    let sides: Vec<_> = skirmish("the_maw").plan(&lib).iter().map(|g| g.side).collect();
    assert_eq!(sides, [crate::Side::Player, crate::Side::Enemy, crate::Side(2)]);
}
#[test]
fn a_new_lobby_opens_on_the_maps_rows_and_leaving_a_menu_match_restores_them() {
    let doc = crate::data::MapDoc::from_value(&serde_json::json!({
        "assemble": true,
        "alliance_change": false,
        "teams": [{"race": 0}, {"race": 3}],
        "players": [
            {"playable": true, "team": 0, "race": 0},
            {"playable": true, "team": 1, "race": 3},
            {"playable": true, "team": 0, "race": 0},
            {"playable": true, "team": 1, "race": 3}
        ]
    }));
    let mut sk = bare_skirmish(true, 1);
    sk.map_doc = doc;
    sk.opening_rows();
    let points = sk.victory_limit;
    // The previous match: a computer on team 2, the joiner on the second Navy row, the host's fleet, the seat names.
    sk.slots[1].kind = Kind::Computer;
    sk.slots[2].kind = Kind::Human;
    sk.slots[0].fleet.push("Ship_Navy_Cutter".into());
    sk.seat_names = vec!["accbar".into(), "".into(), "SYPIAC".into()];
    sk.seat = Some(0);
    sk.opening_rows();
    assert_eq!(sk.victory_limit, points, "the Create screen's victory points stay");
    assert!(sk.seat_names.is_empty() && sk.seat.is_none());
    assert_eq!(
        sk.slots.iter().map(|s| (s.kind, s.race, s.flag)).collect::<Vec<_>>(),
        [(Kind::Human, Race::Navy, 0), (Kind::Open, Race::Procyon, 0), (Kind::Open, Race::Navy, 0), (Kind::Open, Race::Procyon, 0)]
    );
    assert!(sk.slots.iter().all(|s| s.fleet.is_empty()));

    sk.slots[1].kind = Kind::Computer;
    sk.seat_names = vec!["accbar".into()];
    sk.seat = Some(2);
    let mut world = bevy::prelude::World::new();
    world.insert_resource(sk.clone());
    world.insert_resource(crate::commands::net::MenuMatch);
    crate::commands::net::end_match(&mut world);
    let restored = world.resource::<Skirmish>();
    assert_eq!(restored.slots[1].kind, Kind::Open, "a menu match ends on the map's own rows");
    assert!(restored.seat_names.is_empty() && restored.seat.is_none());
    assert!(!world.contains_resource::<crate::commands::net::MenuMatch>());
    // A single-player skirmish keeps the lobby the player built.
    let mut alone = bevy::prelude::World::new();
    alone.insert_resource(sk);
    crate::commands::net::end_match(&mut alone);
    assert_eq!(alone.resource::<Skirmish>().slots[1].kind, Kind::Computer);
}

#[test]
#[ignore = "needs imported assets"]
fn open_map_locks_fleet_type_to_team_and_needs_a_fleet() {
    let mut sk = skirmish("red_rover");
    assert_eq!((sk.slots[0].race, sk.slots[1].race), (Race::Navy, Race::Pirate));
    assert!(sk.slots.iter().skip(1).all(|s| s.kind == Kind::Open), "retail: you alone, every other slot Open");
    assert_eq!(sk.launch_error(), Some("No opponent: open another slot on a different team."));
    sk.choose(Cell::Player(1), Choice::Computer);
    assert_eq!(sk.launch_error(), Some("IDGS_TPFRONTENDTEXT_SCREENS_ERROR_FLEET"));
    assert!(sk.choices(Cell::Fleet(1)).is_empty() && sk.choices(Cell::Team(0)).is_empty(), "team maps lock fleet type and team");
    sk.slots[0].fleet.push("Ship_Navy_Cutter".into());
    assert_eq!(sk.launch_error(), None);
    let lib = crate::testutil::lib();
    let plan = sk.plan(&lib);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[1].side, crate::Side::Enemy);
    assert!(!plan[1].ships.is_empty() && plan[1].ships.iter().all(|s| s.0.contains("Pirate")), "computer fleet is built from its fleet type");
    // Free-for-all map: you choose the fleet type yourself.
    let mut sk = skirmish("diablo_straight");
    assert_eq!((sk.slots[0].race, sk.slots[0].team, sk.slots[1].kind), (Race::Navy, 0, Kind::Open), "retail: you are Navy, Team 1");
    sk.choose(Cell::Player(1), Choice::Computer);
    assert_eq!((sk.slots[1].race, sk.slots[1].team), (Race::Pirate, 1), "a new computer: Pirate, Team 2");
    assert_eq!(sk.choices(Cell::Team(1))[..2], [Choice::Team(1), Choice::Team(0)], "current team first");
    assert_eq!(sk.choices(Cell::Fleet(0)), [Choice::Fleet(Race::Navy), Choice::Fleet(Race::Pirate), Choice::Fleet(Race::Procyon)]);
    sk.choose(Cell::Player(1), Choice::Close);
    assert_eq!((sk.slots[1].kind, sk.slots[1].race, sk.slots[1].team), (Kind::Closed, Race::Unchosen, -1));
}
#[test]
#[ignore = "needs imported assets"]
fn lobby_actions_edit_slots_and_fleet() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight"); // free-for-all
    sk.fleet_size = 2;
    assert_eq!(sk.slots[0].race, Race::Navy);
    let cheapest = offered(&lib, Race::Navy).len() - 1; // the list is most expensive first; points never limit cheap ships here
    apply(&mut sk, &lib, &Action::PickShip(cheapest));
    for _ in 0..3 {
        apply(&mut sk, &lib, &Action::AddShip);
    }
    assert_eq!(sk.slots[0].fleet.len(), 2, "fleet size limit");
    apply(&mut sk, &lib, &Action::DropShip);
    assert_eq!(sk.slots[0].fleet.len(), 1);
    sk.choose(Cell::Fleet(0), Choice::Fleet(Race::Pirate));
    assert!(sk.slots[0].fleet.is_empty() && sk.slots[0].race == Race::Pirate, "a new fleet type clears the fleet");
    apply(&mut sk, &lib, &Action::PickShip(0));
    apply(&mut sk, &lib, &Action::AddShip);
    sk.choose(Cell::Team(0), Choice::Team(4));
    assert!(sk.slots[0].fleet.len() == 1 && sk.slots[0].team == 4, "the original keeps the fleet when the team changes");
    sk.choose(Cell::Player(2), Choice::Computer);
    assert_eq!(sk.slots[2].kind, Kind::Computer);
}
#[test]
#[ignore = "needs imported assets"]
fn named_crew_cost_victory_points_and_leave_with_their_ship() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    apply(&mut sk, &lib, &Action::PickShip(1));
    apply(&mut sk, &lib, &Action::AddShip);
    let before = sk.points_left(&lib);
    let id = crate::crew_arms::roster("Navy", 0)[0].clone();
    let cost = i64::from(crate::crew_arms::crew_points(&id));
    sk.slots[0].crew_mut(0)[1].push(id.clone());
    assert_eq!(before - sk.points_left(&lib), cost);
    assert_eq!(sk.slots[0].crew_at(&id), Some((0, 1)));
    apply(&mut sk, &lib, &Action::DropShip);
    assert!(sk.slots[0].crew_at(&id).is_none(), "dropping a ship returns its crew");
    assert_eq!(sk.points_left(&lib), 300);
}
#[test]
#[ignore = "needs imported assets"]
fn auto_assign_mixes_hulls_that_fit_and_spends_the_rest_on_crew() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    auto_assign(&mut sk, &lib);
    let h = &sk.slots[0];
    assert_eq!(h.fleet.len(), 5, "a 300-point budget fills five slots");
    assert!(h.fleet.iter().any(|n| n != &h.fleet[0]), "classes are mixed");
    assert!(h.crew.iter().flatten().flatten().count() > 0, "leftover points buy named crew");
    assert!(sk.points_left(&lib) >= 0, "weapon swaps stay inside the budget");
    let left = sk.points_left(&lib);
    assert!((0..30).contains(&left), "nearly everything is spent: {left}");
    // A tiny budget buys the few cheap hulls that fit.
    let mut sk = skirmish("diablo_straight");
    sk.victory_limit = 50;
    auto_assign(&mut sk, &lib);
    assert!(!sk.slots[0].fleet.is_empty() && sk.points_left(&lib) >= 0);
}
#[test]
#[ignore = "needs imported assets"]
fn computers_take_fleet_type_team_and_flag_from_their_slot() {
    let mut sk = skirmish("diablo_straight");
    // Retail, Diablo Strait: row 4 filled first is Navy, Team 4, Navy flag 3 (not the lowest free team or flag).
    sk.choose(Cell::Player(3), Choice::Computer);
    assert_eq!((sk.slots[3].race, sk.slots[3].team, sk.slots[3].flag), (Race::Navy, 3, 3));
    // A fleet type change keeps the team and puts the slot on the new type's flag of the same number.
    sk.choose(Cell::Fleet(3), Choice::Fleet(Race::Pirate));
    assert_eq!((sk.slots[3].race, sk.slots[3].team, sk.slots[3].flag), (Race::Pirate, 3, 3));
    for i in [1, 2, 4] {
        sk.choose(Cell::Player(i), Choice::Computer);
    }
    assert_eq!(
        sk.slots.iter().take(5).map(|s| (s.race, s.team, s.flag)).collect::<Vec<_>>(),
        [(Race::Navy, 0, 0), (Race::Pirate, 1, 1), (Race::Procyon, 2, 2), (Race::Pirate, 3, 3), (Race::Pirate, 4, 4)],
        "Navy, Pirate, Procyon by slot, round again"
    );
    // The human may fly a flag another fleet of the type flies (retail: Navy flag 6 beside a row-7 Navy computer).
    sk.choose(Cell::Player(6), Choice::Computer);
    assert_eq!((sk.slots[6].race, sk.slots[6].flag), (Race::Navy, 6));
    let lib = crate::testutil::lib();
    apply(&mut sk, &lib, &Action::PickFlag(6));
    assert_eq!(sk.slots[0].flag, 6);
    // A team change keeps the flag.
    sk.choose(Cell::Team(4), Choice::Team(0));
    assert_eq!((sk.slots[4].team, sk.slots[4].flag), (0, 4));
}
#[test]
#[ignore = "needs imported assets"]
fn computer_fleets_use_auto_assign_inside_the_victory_limit() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    sk.choose(Cell::Player(1), Choice::Computer);
    sk.slots[0].push_ship("Ship_Navy_Cutter");
    let cost = |sk: &Skirmish| -> (usize, i64) {
        let g = &sk.plan(&lib)[1];
        let ships: i64 = g.ships.iter().map(|(n, ..)| i64::from(lib.classes[lib.index(n)].points)).sum();
        (g.ships.len(), ships)
    };
    let (n, points) = cost(&sk);
    // The share depends on the rolled style (the original's batches take 10-40 % up to 80 % of the points left, cheap fills and big-hull styles
    // differ), so only the hard limits hold for every roll.
    assert!((1..=5).contains(&n) && points <= 300, "{n} ships cost {points}");
    let plan = sk.plan(&lib);
    let crew: Vec<&String> = plan[1].crew.iter().flatten().flatten().collect();
    assert!(crew.iter().all(|id| id.contains("_Navy_")), "computer crews come from the Navy roster: {crew:?}");
    sk.victory_limit = 60;
    let (n, points) = cost(&sk);
    assert!(n > 0 && points <= 60, "a small limit buys cheap hulls: {n} ships cost {points}");
    assert!(sk.plan(&lib)[1].crew.iter().flatten().any(|post| !post.is_empty()), "computer ships carry named crew (retail saves), so their factors follow the posts");
    // Any gun a computer swapped in comes from the retail list (no harpoons, lancers, energy nets).
    // Retail at 1000 points / limit 10 fielded 3-8 ships, not the 1-3 seen at 300.
    (sk.victory_limit, sk.fleet_size) = (1000, 10);
    let (n, points) = cost(&sk);
    assert!((3..=10).contains(&n) && points <= 1000, "1000 points: {n} ships cost {points}");
    assert!(
        sk.plan(&lib)[1].ships.iter().all(|s| !s.0.contains("Tender") && !s.0.contains("Tug") && !s.0.contains("Barge")),
        "retail computers never field support ships or barges"
    );
    let swapped: Vec<String> = sk.plan(&lib)[1].weapons.iter().flat_map(|w| w.values().cloned()).collect();
    assert!(!swapped.is_empty(), "a big budget buys some swaps");
    assert!(swapped.iter().all(|g| super::skirmish::RETAIL_COMPUTER_GUNS.contains(&g.as_str())), "{swapped:?}");
}
#[test]
#[ignore = "needs imported assets"]
fn computer_swaps_stay_in_the_banks_mount_pool_and_the_race_rule() {
    let lib = crate::testutil::lib();
    let mut swaps = 0;
    for salt in 0..40 {
        let mut slot = skirmish::Slot { race: Race::Procyon, ..skirmish("diablo_straight").slots[1].clone() };
        skirmish::auto_build(&mut slot, 1000, 10, &lib, salt, true, Race::Procyon);
        for (ship, fit) in slot.weapons.iter().enumerate() {
            let class = &lib.classes[lib.index(&slot.fleet[ship])];
            for (bank, gun) in fit {
                swaps += 1;
                let first = class.mounts.iter().position(|m| m.bank == *bank).unwrap();
                let mount = lib.guns[&class.mounts[first].gun].mount_type.clone().unwrap();
                assert_eq!(lib.guns[gun].mount_type.as_deref(), Some(mount.as_str()), "{gun} in a {mount} bank");
                assert_ne!(lib.guns[gun].exclusion.as_deref(), Some("Procyon"), "no carronade for a Procyon hull: {gun}");
                assert_ne!(*gun, class.mounts[first].gun, "a draw equal to stock is no swap");
            }
        }
        assert!(slot.spent(&lib) <= 1000, "swaps keep points positive");
    }
    assert!(swaps > 0);
}
#[test]
#[ignore = "needs imported assets"]
fn slot_bar_shows_five_slots_and_follows_the_picked_one() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    sk.fleet_size = 8;
    sk.scroll_slots(10);
    assert_eq!(sk.slot_scroll, 3, "eight slots: the last window starts at slot 4");
    sk.scroll_slots(-10);
    assert_eq!(sk.slot_scroll, 0);
    apply(&mut sk, &lib, &Action::PickShip(offered(&lib, Race::Navy).len() - 1));
    for _ in 0..7 {
        apply(&mut sk, &lib, &Action::AddShip);
    }
    assert_eq!((sk.fleet_pick, sk.slot_scroll), (6, 2), "adding the seventh ship scrolls it into view");
    apply(&mut sk, &lib, &Action::PickFleet(0));
    assert_eq!(sk.slot_scroll, 0);
}
#[test]
#[ignore = "needs imported assets"]
fn create_skirmish_sliders_use_the_retail_ranges() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    assert_eq!((sk.victory_limit, sk.fleet_size), (300, 5));
    apply(&mut sk, &lib, &Action::VictoryLimit(-100));
    assert_eq!(sk.victory_limit, 50);
    apply(&mut sk, &lib, &Action::VictoryLimit(1));
    assert_eq!(sk.victory_limit, 60);
    apply(&mut sk, &lib, &Action::VictoryLimit(500));
    assert_eq!(sk.victory_limit, 1000);
    apply(&mut sk, &lib, &Action::FleetSize(-20));
    assert_eq!(sk.fleet_size, 1);
    apply(&mut sk, &lib, &Action::FleetSize(20));
    assert_eq!(sk.fleet_size, 10);
    // Dragging the knob: the end stops and the step rounding.
    assert_eq!((VICTORY_LIMIT.at(0.0), VICTORY_LIMIT.at(1.0), VICTORY_LIMIT.at(0.5)), (50, 1000, 530));
    assert_eq!((FLEET_SIZE.at(-3.0), FLEET_SIZE.at(0.5), FLEET_SIZE.at(9.0)), (1, 6, 10));
}
#[test]
#[ignore = "needs imported assets"]
fn fleet_screen_starts_blank_and_greys_crew_arms_drop() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("diablo_straight");
    assert!(sk.shown_class(&lib).is_none() && !sk.slot_filled() && !sk.ship_chosen);
    apply(&mut sk, &lib, &Action::PickShip(1));
    assert!(sk.shown_class(&lib).is_some() && !sk.slot_filled(), "a picked hull shows, Crew/Arms/Drop stay greyed");
    apply(&mut sk, &lib, &Action::AddShip);
    assert!(sk.slot_filled());
    apply(&mut sk, &lib, &Action::DropShip);
    assert!(!sk.slot_filled());
}
#[test]
#[ignore = "needs imported assets"]
fn fleet_screen_offers_every_fleet_type_without_story_hulls() {
    let lib = crate::testutil::lib();
    for (race, name) in [(Race::Navy, "Navy"), (Race::Pirate, "Pirate"), (Race::Procyon, "Procyon")] {
        let list = offered(&lib, race);
        assert!(list.len() >= 5, "{name}: {}", list.len());
        assert!(list.iter().all(|&i| lib.classes[i].race == name && lib.classes[i].skirmish));
        assert!(list.iter().all(|&i| lib.classes[i].name != "Ship_Pirate_Silver"), "Silver's ship is not offered in retail");
    }
    assert!(offered(&lib, Race::Unchosen).is_empty());
}
#[test]
#[ignore = "needs imported assets"]
fn computer_crews_come_from_the_human_fleet_types_roster() {
    let lib = crate::testutil::lib();
    for (human, name) in [(Race::Navy, "Navy"), (Race::Pirate, "Pirate"), (Race::Procyon, "Procyon")] {
        let roster = crate::crew_arms::roster(name, 0);
        let mut slot = skirmish::Slot { race: Race::Procyon, ..skirmish("diablo_straight").slots[1].clone() };
        (slot.fleet, slot.weapons, slot.names, slot.crew) = Default::default();
        skirmish::auto_build(&mut slot, 1000, 10, &lib, 1, true, human);
        let crew: Vec<&String> = slot.crew.iter().flatten().flatten().collect();
        assert!(!crew.is_empty() && crew.iter().all(|id| roster.contains(id)), "{name}: {crew:?}");
    }
}
#[test]
fn battle_entry_removes_menu_and_descendants_only() {
    for source in [Screen::SinglePlayer, Screen::Lobby] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin)).init_state::<Screen>().add_systems(OnEnter(Screen::Battle), clear_menu);
        // This test exercises state transitions/cleanup without renderer-dependent menu building.
        app.update();
        app.world_mut().resource_mut::<NextState<Screen>>().set(source);
        app.update();
        let root = app.world_mut().spawn(MenuRoot).id();
        let child = app.world_mut().spawn(ChildOf(root)).id();
        let grandchild = app.world_mut().spawn(ChildOf(child)).id();
        let battle_ui = app.world_mut().spawn_empty().id();
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
        app.update();
        assert_eq!(*app.world().resource::<State<Screen>>().get(), Screen::Battle);
        for e in [root, child, grandchild] {
            assert!(app.world().get_entity(e).is_err());
        }
        assert!(app.world().get_entity(battle_ui).is_ok());
        // Returning to the same screen must not leave a new menu behind on relaunch.
        app.world_mut().resource_mut::<NextState<Screen>>().set(source);
        app.update();
        let root = app.world_mut().spawn(MenuRoot).id();
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
        app.update();
        assert!(app.world().get_entity(root).is_err());
    }
}

#[test]
#[ignore = "needs imported assets"]
fn loading_a_fleet_crew_or_arms_profile_restores_what_was_saved_and_refuses_what_does_not_fit() {
    use crate::profiles::Kind as K;
    let lib = crate::testutil::lib();
    let mut sk = skirmish("red_rover");
    sk.slots[0].race = Race::Navy;
    sk.fleet_size = 5;
    sk.victory_limit = 1000;
    apply(&mut sk, &lib, &Action::AutoAssign);
    let human = sk.slots.iter().position(|s| s.kind == Kind::Human).unwrap();
    assert!(sk.slots[human].fleet.len() >= 2);
    let id = crate::crew_arms::roster("Navy", 0)[0].clone();
    sk.slots[human].crew_mut(0)[0] = vec![id.clone()];
    let before = sk.slots[human].clone();
    let fleet = before.profile_of(K::Fleet, 0);
    // Save, drop the fleet, load: the same hulls come back, with stock guns and no crew.
    sk.slots[human].clear_fleet();
    assert_eq!(sk.slots[human].apply_profile(K::Fleet, &fleet, 0, &lib, 1000, 5), Ok(()));
    let after = &sk.slots[human];
    assert_eq!(after.fleet, before.fleet);
    assert!(after.crew.iter().flatten().all(Vec::is_empty) && after.weapons.iter().all(|w| w.is_empty()), "a fleet is hulls only");
    // Arms saved from one Man-O-War load onto another.
    let mut two = sk.slots[human].clone();
    two.clear_fleet();
    two.push_ship("Ship_Navy_ManOWar");
    two.push_ship("Ship_Navy_ManOWar");
    let class = &lib.classes[lib.index("Ship_Navy_ManOWar")];
    let (bank, first) = crate::crew_arms::selectable_banks(&lib, class)[0];
    let cost = |g: &str| crate::crew_arms::bank_cost(&lib, class, bank, g).unwrap_or(0);
    let swap = |g: &&String| cost(g) > cost(&class.mounts[first].gun) && crate::crew_arms::bank_compatible(&lib, class, bank, g);
    let gun = lib.guns.keys().find(swap).unwrap().clone();
    two.weapons[0].insert(bank, gun);
    let arms = two.profile_of(K::Arms, 0);
    assert_eq!(two.apply_profile(K::Arms, &arms, 1, &lib, 1000, 5), Ok(()));
    assert_eq!(two.weapons[1], two.weapons[0]);
    // Over a lowered budget: a load that adds cost is refused, one that adds none still goes through.
    let spent = two.spent(&lib) as u32;
    let mut stock = arms.clone();
    stock.ships[0].arms.clear();
    assert_eq!(two.clone().apply_profile(K::Arms, &arms, 1, &lib, spent - 1, 5), Ok(()), "same guns again: no extra cost");
    assert_eq!(two.clone().apply_profile(K::Arms, &stock, 1, &lib, spent - 1, 5), Ok(()), "back to stock costs less");
    // Crew belongs to its hull class and may not be posted twice.
    let crew = before.profile_of(K::Crew, 0);
    sk.slots[human].crew_mut(0)[0] = vec![id.clone()];
    assert!(sk.slots[human].apply_profile(K::Crew, &crew, 1, &lib, 1000, 5).is_err() || before.fleet[0] == before.fleet[1]);
    let mut twice = crew.clone();
    twice.ships[0].class = before.fleet[1].clone();
    assert!(sk.slots[human].apply_profile(K::Crew, &twice, 1, &lib, 1000, 5).is_err(), "the crew member is posted on ship 0");
    // The budget and the fleet size limit are kept.
    let mut empty = sk.slots[human].clone();
    empty.clear_fleet();
    assert_eq!(empty.apply_profile(K::Fleet, &fleet, 0, &lib, 10, 5), Err("Not enough victory points."));
    assert!(sk.slots[human].apply_profile(K::Fleet, &fleet, 0, &lib, 1000, 1).is_err());
    assert_eq!(sk.slots[human].fleet, before.fleet, "a refused load leaves the fleet alone");
}

#[test]
fn two_quick_clicks_on_one_row_make_a_double_click() {
    let mut c = ClickClock::default();
    assert!(!c.double(0, 3, 10.0), "the first click only picks");
    assert!(c.double(0, 3, 10.3), "a second click within the window on the same row");
    assert!(!c.double(0, 3, 10.4), "the double-click is spent: a third click starts over");
    assert!(!c.double(0, 3, 11.0));
    assert!(!c.double(0, 3, 11.5), "too slow");
    assert!(!c.double(0, 4, 11.6), "another row");
    assert!(!c.double(1, 4, 11.7), "another list");
    assert!(c.double(1, 4, 11.8));
}

#[test]
#[ignore = "needs imported assets"]
fn a_hull_over_the_points_left_is_refused_with_a_reason() {
    let lib = crate::testutil::lib();
    let mut sk = skirmish("red_rover");
    sk.slots[0].race = Race::Navy;
    sk.fleet_size = 5;
    sk.victory_limit = 100; // dearer than every frigate-class hull, cheaper than the StarHammer
    apply(&mut sk, &lib, &Action::PickShip(0));
    apply(&mut sk, &lib, &Action::AddShip);
    assert!(sk.human().unwrap().fleet.is_empty());
    assert_eq!(sk.error, Some("Not enough victory points."));
    apply(&mut sk, &lib, &Action::PickShip(offered(&lib, Race::Navy).len() - 1));
    assert_eq!(sk.error, None, "picking another hull clears the message");
    apply(&mut sk, &lib, &Action::AddShip);
    assert_eq!(sk.human().unwrap().fleet.len(), 1, "an affordable hull is added");
}
#[test]
fn computer_style_roll_odds_follow_points_and_slots() {
    use skirmish::style_list;
    let count = |l: &[u8], s: u8| l.iter().filter(|&&x| x == s).count();
    let l = style_list(300, 5);
    assert_eq!(l.len(), 9, "300 points, 5 slots: styles 3 and 4 are absent");
    assert_eq!([0, 1, 2, 3, 4, 5].map(|s| count(&l, s)), [6, 1, 1, 0, 0, 1]);
    let l = style_list(200, 7);
    assert_eq!(count(&l, 4), 1, "under 30 points per slot with more than 6 slots allows style 4");
    assert_eq!(count(&style_list(200, 6), 4), 0, "needs more than 6 slots");
    assert_eq!(count(&style_list(210, 7), 4), 0, "30 points per slot is not under 30");
    let l = style_list(600, 4);
    assert_eq!((count(&l, 3), l.len()), (1, 10), "600 points and 4 slots allow style 3");
    assert_eq!(style_list(1000, 10).len(), 10, "style 3 joins and 100 points per slot keeps 4 out");
    assert_eq!(style_list(600, 21).len(), 11, "both 3 and 4 can join (under 30 per slot, more than 6 slots)");
    assert_eq!(count(&style_list(599, 10), 3), 0);
}

#[test]
fn computer_batch_fractions_and_hull_count() {
    use skirmish::{batch_fractions, hull_count};
    assert_eq!(batch_fractions(0, 0.0, 0.0), (0.5, 0.1));
    let (a, b) = batch_fractions(0, 1.0, 1.0);
    assert!((a - 0.7).abs() < 1e-9 && (b - 0.3).abs() < 1e-9);
    let (a, b) = batch_fractions(1, 0.5, 0.5);
    assert!((a - 0.5).abs() < 1e-9 && (b - 0.3).abs() < 1e-9);
    let (a, b) = batch_fractions(2, 0.5, 0.0);
    assert!((a - 0.7).abs() < 1e-9 && b == 0.0, "style 2 has no second share");
    // u2 = 0.25 makes the cosine zero: no extra hulls beyond the minimum m.
    assert_eq!(hull_count(0.5, 0.25, 1, 5), 1);
    // u2 = 0: z = sqrt(-2 ln 0.1) = 2.146, 1.5 z = 3.2 -> 3, plus m = 1.
    assert_eq!(hull_count(0.1, 0.0, 1, 5), 4);
    assert_eq!(hull_count(0.1, 0.0, 1, 2), 2, "capped by the free slots");
    assert_eq!(hull_count(0.1, 0.0, 3, 2), 3, "but never below the minimum");
}

#[test]
fn computer_hull_price_window_has_a_floor_of_22() {
    use skirmish::price_window;
    assert_eq!(price_window(100, 1000, 1000), (50, 150));
    assert_eq!(price_window(100, 60, 1000), (50, 60), "the batch's room caps the high end");
    assert_eq!(price_window(100, 30, 1000), (30, 30), "and the low end");
    assert_eq!(price_window(10, 1000, 1000), (5, 22), "an average of 10 still allows 22");
    assert_eq!(price_window(100, 0, 1000), (0, 22), "no room left: hulls up to 22");
    assert_eq!(price_window(100, -5, 1000), (0, 22));
    assert_eq!(price_window(100, 1000, 15), (50, 15), "never above the points left");
}
#[test]
#[ignore = "needs imported assets"]
fn every_computer_roll_builds_a_fleet() {
    let lib = crate::testutil::lib();
    for limit in [300, 340] {
        let mut spent = vec![];
        for salt in 0..20 {
            let mut slot = skirmish::Slot { race: Race::Navy, ..skirmish("diablo_straight").slots[1].clone() };
            (slot.fleet, slot.weapons, slot.names, slot.crew) = Default::default();
            skirmish::auto_build(&mut slot, limit, 5, &lib, salt * 7 + 1, true, Race::Navy);
            assert!(!slot.fleet.is_empty(), "limit {limit} salt {salt}: no ships");
            spent.push(slot.spent(&lib));
        }
        eprintln!("limit {limit}: {spent:?}");
        assert!(spent.iter().filter(|&&p| p > i64::from(limit) - 10).count() >= 10, "most fleets spend the budget to the point: {spent:?}");
    }
}

#[test]
fn menu_track_starts_silent_until_the_music_slider_is_applied() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default())).init_asset::<bevy::audio::AudioSource>().add_systems(Update, start_music);
    app.update();
    let mut q = app.world_mut().query_filtered::<&PlaybackSettings, With<MenuMusic>>();
    let s = q.single(app.world()).expect("one menu track");
    assert_eq!(s.volume, bevy::audio::Volume::Linear(0.0), "not at full level while the saved music volume is still unapplied");
}

#[test]
fn the_developer_console_option_is_off_by_default_listed_on_display_and_saved() {
    let mut s = Settings::default();
    assert!(!s.console, "off by default");
    let row = |s: &Settings| s.rows(true).into_iter().find(|r| r.0 == Setting::Console).map(|r| (r.1, r.2));
    assert_eq!(row(&s), Some(("Developer Console", "Off".to_string())));
    s.step(Setting::Console);
    assert!(s.console && row(&s).unwrap().1 == "On");
    s.step(Setting::RestoreDisplay);
    assert!(s.console, "restoring the display defaults leaves it alone");
    assert!(!s.rows(false).iter().any(|r| r.0 == Setting::Console), "not on the Sound screen");
}

#[test]
fn the_update_check_option_is_on_by_default_listed_on_display_and_saved() {
    let mut s = Settings::default();
    assert!(s.update_check, "on by default (#894)");
    let row = |s: &Settings| s.rows(true).into_iter().find(|r| r.0 == Setting::UpdateCheck).map(|r| (r.1, r.2));
    assert_eq!(row(&s), Some(("Check for Updates", "On".to_string())));
    s.step(Setting::UpdateCheck);
    assert!(!s.update_check && row(&s).unwrap().1 == "Off");
    s.step(Setting::RestoreDisplay);
    assert!(!s.update_check, "restoring the display defaults leaves it alone");
    assert!(!s.rows(false).iter().any(|r| r.0 == Setting::UpdateCheck), "not on the Sound screen");
}

#[test]
fn the_fps_counter_setting_is_off_by_default_and_not_a_menu_row() {
    let s = Settings::default();
    assert!(!s.fps, "off by default");
    assert!(!s.rows(true).iter().any(|r| r.1.to_lowercase().contains("fps")), "only the console command changes it");
}

/// #545: the views redraw only when `MenuModel::key` changes, so every flag a view draws from must be in it.
#[test]
#[ignore = "needs imported assets"]
fn dialog_and_panel_flags_change_the_menu_key() {
    use bevy::ecs::system::SystemState;
    let mut world = World::new();
    world.insert_resource(skirmish("red_rover"));
    world.insert_resource(crate::testutil::lib());
    world.insert_resource(State::new(Screen::Lobby));
    world.insert_resource(ModList::from(vec![]));
    world.init_resource::<SaveUi>();
    world.init_resource::<Bindings>();
    world.init_resource::<CtrlUi>();
    world.init_resource::<Settings>();
    world.init_resource::<MissionList>();
    world.init_resource::<crate::stats::GameStats>();
    world.insert_resource(crate::scenario::Outcome::Playing);
    world.init_resource::<crate::scenario::EndMessage>();
    world.init_resource::<crate::rules::MissionScreen>();
    world.init_resource::<NetMenu>();
    world.init_resource::<crate::commands::net::Notice>();
    let window = Window::default();
    let mut model: SystemState<MenuModel> = SystemState::new(&mut world);
    let mut last = model.get(&world).unwrap().key(&window);
    let flips: [fn(&mut Skirmish); 3] = [|sk| sk.map_info = true, |sk| sk.arms_open = true, |sk| sk.arms_tab = true];
    for (i, flip) in flips.into_iter().enumerate() {
        flip(&mut world.resource_mut::<Skirmish>());
        let key = model.get(&world).unwrap().key(&window);
        assert_ne!(key, last, "flag {i} must change the key, or the screen does not redraw");
        last = key;
    }
    // The game list's rows and a notice (#750 phase 4 I) redraw it too.
    world.resource_mut::<NetMenu>().address = "10.0.0.5".into();
    let key = model.get(&world).unwrap().key(&window);
    assert_ne!(key, last, "the game list's state must change the key");
    world.resource_mut::<crate::commands::net::Notice>().0 = Some("the host left".into());
    assert_ne!(model.get(&world).unwrap().key(&window), key, "a notice must change the key");
}

/// A skirmish with a human and a computer slot on an open or historical map, no assets needed (the retail button table reads only this).
pub(super) fn bare_skirmish(open: bool, human_ships: usize) -> Skirmish {
    let slot = |player, kind, team| Slot { player, name: format!("p{player}"), kind, race: Race::Navy, team, flag: 0, fleet: vec![], weapons: vec![], names: vec![], crew: vec![] };
    let mut human = slot(0, Kind::Human, 0);
    human.fleet = vec!["Ship_Navy_Cutter".into(); human_ships];
    Skirmish {
        map: None,
        slots: vec![human, slot(1, Kind::Computer, 1)],
        maps: vec![],
        selected: 0,
        historical: !open,
        fleet_size: 5,
        draw: 0,
        victory_limit: 300,
        map_doc: crate::data::MapDoc::from_value(&serde_json::json!({ "assemble": open })),
        error: None,
        dropdown: None,
        name_open: false,
        flag_picker: false,
        ship_pick: 0,
        ship_chosen: false,
        view_slot: false,
        fleet_pick: 0,
        slot_scroll: 0,
        seat_names: vec![],
        seat: None,
        map_scroll: 0,
        scroll: 0,
        arms_open: false,
        arms_tab: false,
        map_info: false,
        profile: None,
    }
}

fn button(screen: Screen, impl_: &str, sk: &Skirmish) -> Option<RetailButton> {
    retail_button(
        screen,
        impl_,
        &ButtonContext { page: None, skirmish: sk, outcome: crate::scenario::Outcome::Playing, net: None, net_lobby: false, seats: None, next_mission: false },
    )
}

#[test]
fn retail_buttons_navigate_the_front_end() {
    let sk = bare_skirmish(true, 1);
    assert!(matches!(button(Screen::Main, "Open Single Player Menu Button", &sk), Some(RetailButton::Run(Action::Goto(Screen::SinglePlayer)))));
    assert!(matches!(button(Screen::Main, "Open Next Screen Button", &sk), Some(RetailButton::Run(Action::Quit))));
    assert!(matches!(button(Screen::SinglePlayer, "Open Prev Arrow Button", &sk), Some(RetailButton::Run(Action::Goto(Screen::Main)))));
    assert!(matches!(button(Screen::CreateSkirmish, "Open Prev Arrow Button", &sk), Some(RetailButton::Run(Action::Goto(Screen::SinglePlayer)))));
    assert!(matches!(button(Screen::CreateSkirmish, "Open Next Arrow Button", &sk), Some(RetailButton::Run(Action::Goto(Screen::Lobby)))));
    assert!(matches!(button(Screen::Fleet, "Open Next Arrow Button", &sk), Some(RetailButton::Run(Action::Goto(Screen::Lobby)))));
    assert!(matches!(button(Screen::Tutorial, "Start Basic Training Tutorial Button", &sk), Some(RetailButton::Run(Action::Tutorial("basic_tutorial")))));
    // Not in the table: art and lists, a button of another screen, and the multiplayer buttons (the view greys those out).
    assert!(button(Screen::Main, "Front End Screen Backdrop", &sk).is_none());
    assert!(button(Screen::Lobby, "Open Prev Arrow Button", &sk).is_none());
    assert!(button(Screen::Main, "Open Multiplayer Menu Button", &sk).is_none());
}

#[test]
fn launch_is_greyed_until_the_lobby_can_start_and_ship_selection_needs_an_open_map() {
    let ready = bare_skirmish(true, 2);
    assert!(matches!(button(Screen::Lobby, "Open Next Screen Button", &ready), Some(RetailButton::Run(Action::Launch))));
    assert!(matches!(button(Screen::Lobby, "Open Ship Selection Screen", &ready), Some(RetailButton::Run(Action::Goto(Screen::Fleet)))));
    let no_fleet = bare_skirmish(true, 0);
    assert!(matches!(button(Screen::Lobby, "Open Next Screen Button", &no_fleet), Some(RetailButton::Disabled)));
    let mut alone = bare_skirmish(false, 0);
    alone.slots[1].kind = Kind::Open;
    assert!(matches!(button(Screen::Lobby, "Open Next Screen Button", &alone), Some(RetailButton::Disabled)), "no opponent");
    assert!(button(Screen::Lobby, "Open Ship Selection Screen", &bare_skirmish(false, 0)).is_none(), "historical maps bring their own fleets");
}

#[test]
fn fleet_screen_buttons_follow_the_pick_and_the_fleet() {
    let mut sk = bare_skirmish(true, 2);
    let state = |sk: &Skirmish, n: &str| button(Screen::Fleet, n, sk);
    assert!(matches!(state(&sk, "Open Ship Selection Screen"), Some(RetailButton::CurrentTab)));
    for n in ["Open Crew Selection Screen", "Open Arms Selection Screen", "Drop Ship From Fleet Button"] {
        assert!(matches!(state(&sk, n), Some(RetailButton::Run(_))), "{n}: a ship is in the picked slot");
    }
    assert!(matches!(state(&sk, "Add Ship To Fleet Button"), Some(RetailButton::Disabled)), "no hull type clicked");
    sk.ship_chosen = true;
    assert!(matches!(state(&sk, "Add Ship To Fleet Button"), Some(RetailButton::Run(Action::AddShip))));
    sk.fleet_pick = 2;
    for n in ["Open Crew Selection Screen", "Open Arms Selection Screen", "Drop Ship From Fleet Button"] {
        assert!(matches!(state(&sk, n), Some(RetailButton::Disabled)), "{n}: the picked slot is empty");
    }
    assert!(matches!(state(&sk, "Open Save Fleet Profile Dialog Button"), Some(RetailButton::Run(_))));
    sk.slots[0].fleet.clear();
    assert!(state(&sk, "Open Save Fleet Profile Dialog Button").is_none(), "an empty fleet cannot be saved (the view greys the button)");
    assert!(matches!(state(&sk, "Open Load Fleet Profile Dialog Button"), Some(RetailButton::Run(_))));
}

#[test]
fn in_game_menu_buttons_depend_on_the_page_and_the_outcome() {
    let sk = bare_skirmish(true, 1);
    let with =
        |page, outcome, n: &str| retail_button(Screen::Battle, n, &ButtonContext { page, skirmish: &sk, outcome, net: None, net_lobby: false, seats: None, next_mission: false });
    use crate::scenario::Outcome;
    assert!(matches!(with(Some(Page::Menu), Outcome::Playing, "Open Previous Screen Button"), Some(RetailButton::Run(Action::Ingame(None)))));
    assert!(matches!(with(Some(Page::Options), Outcome::Playing, "Open Previous Screen Button"), Some(RetailButton::Run(Action::Ingame(Some(Page::Menu))))));
    assert!(matches!(with(Some(Page::Summary), Outcome::Playing, "Open Next Arrow Button"), Some(RetailButton::Run(Action::Ingame(Some(Page::Menu))))));
    assert!(matches!(with(Some(Page::Summary), Outcome::Victory, "Open Next Arrow Button"), Some(RetailButton::Run(Action::QuitToMenu))));
    assert!(matches!(with(Some(Page::Save), Outcome::Playing, "Load or Save Campaign Button"), Some(RetailButton::Run(Action::DoSave))));
    assert!(matches!(with(Some(Page::Load), Outcome::Playing, "Load or Save Campaign Button"), Some(RetailButton::Run(Action::DoLoad))));
}

/// Walks the in-game menu's sub-state through a battle: it exists only in `Screen::Battle`, starts closed, follows Esc
/// (`Overlay::after_esc`), gates the systems that run on a closed or open overlay, and goes away with the battle.
#[test]
fn the_in_game_menu_overlay_walks_its_transitions() {
    #[derive(Resource, Default)]
    struct Ran {
        closed: u32,
        active: u32,
    }
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        .init_state::<Screen>()
        .add_sub_state::<Overlay>()
        .init_resource::<Ran>()
        .add_systems(Update, ((|mut r: ResMut<Ran>| r.closed += 1).run_if(overlay_closed), (|mut r: ResMut<Ran>| r.active += 1).run_if(menu_active)));
    let overlay = |app: &App| app.world().get_resource::<State<Overlay>>().map(|s| *s.get());
    let step = |app: &mut App, to: Option<Overlay>| {
        if let Some(to) = to {
            app.world_mut().resource_mut::<NextState<Overlay>>().set(to);
        }
        app.update();
        app.update(); // a change set in one frame lands in the next
    };
    app.update();
    assert_eq!(overlay(&app), None, "no overlay in the front end");
    app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
    app.update();
    assert_eq!(overlay(&app), Some(Overlay::Closed), "a battle starts with the menu closed");
    let ran = |app: &App| (app.world().resource::<Ran>().closed, app.world().resource::<Ran>().active);
    let before = ran(&app);
    app.update();
    assert_eq!(ran(&app), (before.0 + 1, before.1), "closed: battle systems run, menu systems do not");

    // Esc walks Menu -> Options -> Controls, then back out step by step, and closes from the menu page.
    let to = Overlay::after_esc(None);
    assert_eq!(to, Overlay::Open(Page::Menu));
    step(&mut app, Some(to));
    assert_eq!(overlay(&app), Some(Overlay::Open(Page::Menu)));
    let before = ran(&app);
    app.update();
    assert_eq!(ran(&app), (before.0, before.1 + 1), "open: menu systems run, battle systems do not");
    step(&mut app, Some(Overlay::Open(Page::Controls)));
    assert_eq!(overlay(&app), Some(Overlay::Open(Page::Controls)));
    assert_eq!(Overlay::after_esc(Some(Page::Controls)), Overlay::Open(Page::Options));
    assert_eq!(Overlay::after_esc(Some(Page::Audio)), Overlay::Open(Page::Options));
    assert_eq!(Overlay::after_esc(Some(Page::Display)), Overlay::Open(Page::Options));
    assert_eq!(Overlay::after_esc(Some(Page::Graphics)), Overlay::Open(Page::Options));
    assert_eq!(Overlay::after_esc(Some(Page::Comfort)), Overlay::Open(Page::Options));
    assert_eq!(Overlay::after_esc(Some(Page::Options)), Overlay::Open(Page::Menu));
    assert_eq!(Overlay::after_esc(Some(Page::Save)), Overlay::Open(Page::Menu));
    assert_eq!(Overlay::after_esc(Some(Page::Summary)), Overlay::Open(Page::Menu));
    step(&mut app, Some(Overlay::after_esc(Some(Page::Menu))));
    assert_eq!(overlay(&app), Some(Overlay::Closed), "Esc on the menu page closes it");

    // Leaving the battle with the menu open removes the overlay; a new battle starts closed.
    step(&mut app, Some(Overlay::Open(Page::Save)));
    app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Main);
    step(&mut app, None);
    assert_eq!(overlay(&app), None);
    app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
    step(&mut app, None);
    assert_eq!(overlay(&app), Some(Overlay::Closed));
}

/// A `--lobby` launch (a tool waits on the process) ends when the battle is left for the main menu; interactive play, which has no
/// `LobbyScenario`, stays in the menu.
#[test]
fn leaving_a_lobby_scenario_battle_exits_the_process() {
    for (scenario, exits) in [(true, true), (false, false)] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(Screen::Battle)
            .add_message::<AppExit>()
            .add_systems(OnEnter(Screen::Main), exit_after_lobby_scenario);
        if scenario {
            app.insert_resource(LobbyLaunch::parse("map=border_dispute;slots=human,computer").unwrap());
        }
        app.update();
        assert!(app.world_mut().resource_mut::<Messages<AppExit>>().drain().next().is_none(), "no exit while the battle is on");
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Main);
        app.update();
        let sent = app.world_mut().resource_mut::<Messages<AppExit>>().drain().count();
        assert_eq!(sent > 0, exits, "lobby scenario: {scenario}");
    }
}
