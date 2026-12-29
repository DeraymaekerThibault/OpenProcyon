use super::fitting::{FitError, family};
use super::view::{crew_rows, weapon_rows};
use super::*;
#[test]
#[allow(deprecated)] // Interaction, see pointer.rs
fn widgets_play_rollover_once_and_select_on_press() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_message::<crate::audio::Sfx>().add_systems(Update, button_sounds);
    let tab = app.world_mut().spawn((Action::Tab, Interaction::None)).id();
    let add = app.world_mut().spawn((Action::Assign("x".into()), Interaction::None)).id();
    let mut heard = |e: Entity, i: Interaction| -> Vec<String> {
        *app.world_mut().get_mut::<Interaction>(e).unwrap() = i;
        app.update();
        app.world_mut().resource_mut::<Messages<crate::audio::Sfx>>().drain().map(|s| s.name).collect()
    };
    assert_eq!(heard(tab, Interaction::Hovered), ["FE_Button_Rollover"]);
    assert_eq!(heard(tab, Interaction::Pressed), ["FE_Button_Select"]);
    assert!(heard(tab, Interaction::Hovered).is_empty(), "releasing the press is silent");
    assert_eq!(heard(add, Interaction::Pressed), ["FE_List_Rollover", "FE_Add"]);
}
#[test]
#[ignore = "needs imported assets"]
fn a_gun_reads_its_own_gunner_slot() {
    let mut posts = CrewPosts(Default::default());
    posts.0[0] = vec!["Crew_Navy_BenH".into()];
    assert_eq!(posts.gunner_skill(Some(0)), 0.5);
    assert_eq!(posts.gunner_skill(Some(1)), 0.0, "an empty slot without a captain or first mate: skill 0");
    assert_eq!(posts.gunner_skill(None), 0.0, "a bank without a slot: the same");
    // #939: an empty slot is manned by the stand-in, the captain, failing that the first mate.
    posts.0[2] = vec!["Crew_General_Navy_Green".into()];
    assert!((posts.gunner_skill(Some(1)) - 0.3).abs() < 1e-6, "the first mate stands in");
    posts.0[1] = vec!["Crew_General_Navy_Elite".into()];
    assert!((posts.gunner_skill(Some(1)) - 0.8).abs() < 1e-6, "the captain before the first mate");
    assert_eq!(posts.gunner_skill(Some(0)), 0.5, "a seated gunner is still his own");
}
#[test]
#[ignore = "needs imported assets"]
fn campaign_screen_without_surviving_ships_still_offers_continue() {
    let lib = crate::testutil::lib();
    let model = campaign_screen_model(&CampaignPoints::default(), &lib, &[], &mut Choice::default());
    assert!(model.open);
    assert_eq!(model.detail, "No surviving own ship.");
    assert!(model.fit.is_none());
    assert!(model.navigation.iter().any(|(_, action)| *action == Action::Close));
}

#[test]
#[ignore = "needs imported assets"]
fn crew_rows_list_the_assigned_member_once_as_a_return() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Torpedo")];
    let roster = roster(&class.race, 0);
    let (first, second) = (roster[0].clone(), roster[1].clone());
    let mut points = CampaignPoints::default();
    points.outfit.hired.push(second.clone());
    let rows = crew_rows(&points, class, 1, std::slice::from_ref(&first));
    assert_eq!(rows[0].1, Action::Reserve(first.clone()));
    assert!(!rows[1..].iter().any(|(_, a)| matches!(a, Action::Assign(id) | Action::Recruit(id) if *id == first)));
    assert!(rows.iter().any(|(_, a)| *a == Action::Assign(second.clone())), "a hired member is offered for assignment");
    assert!(rows.iter().any(|(_, a)| matches!(a, Action::Recruit(_))), "the rest of the race's crew can be recruited");
    points.outfit.hired.push("Crew_Navy_JimHawkins".into());
    let rows = crew_rows(&points, class, 0, &[DEFAULT_CREWMAN.into()]);
    assert!(
        !rows.iter().any(|(_, a)| matches!(a, Action::Assign(id) | Action::Recruit(id) | Action::Reserve(id) if is_command_crew(id) || id == DEFAULT_CREWMAN)),
        "neither the command crew nor the default hand are offered"
    );
}
/// Retail Man-O-War saves (docs/re/crew.md): helmsman Navigation 9 -> navigator factor 1.5, engineers 9/9/8 -> 1.491667,
/// empty posts -> 1.125 (relative to an uncrewed ship: / 1.125).
#[test]
#[ignore = "needs imported assets"]
fn post_factors_match_retail_saves() {
    let mut posts = CrewPosts(Default::default());
    posts.0[3] = vec!["Crew_Canid_Navy_EngelbertF".into()];
    posts.0[4] = ["Crew_Navy_Gerspach", "Crew_Arc_Navy_JWhorfin", "Crew_Opto_Navy_Bretina"].map(String::from).to_vec();
    assert!((posts.post_factor(3, "navigation", 1) * 1.125 - 1.5).abs() < 1e-5);
    assert!((posts.post_factor(4, "engineering", 3) * 1.125 - 1.491667).abs() < 1e-5);
    assert!((CrewPosts(Default::default()).post_factor(4, "engineering", 3) - 1.0).abs() < 1e-6);
    assert!((skill_factor(0.7) * 1.125 - 1.425).abs() < 1e-5, "skill 7: the computer Carrack's saved factor");
}
/// A class with no engineer post is rated on its captain: 1 + 0.05 x the captain's rating (retail Sloops: 1.05 with an empty
/// captain post, 1.30 under a rating-6 captain), scan range likewise on the lookouts.
#[test]
fn a_post_a_class_lacks_is_rated_on_its_captain() {
    let posts = CrewPosts(Default::default());
    assert!((posts.post_factor(4, "engineering", 0) * 1.125 - 1.05).abs() < 1e-6);
    assert!((posts.scan(&[0; 8]) - 1.05).abs() < 1e-6, "no lookout post, no captain: sight x 1.05");
    assert!((posts.scan(&[0, 1, 0, 1, 1, 0, 0, 1]) - 1.125).abs() < 1e-6, "an empty lookout post: sight x 1.125");
}
#[test]
#[ignore = "needs imported assets"]
fn a_rated_captain_sets_the_factor_of_a_missing_post() {
    let mut posts = CrewPosts(Default::default());
    posts.0[1] = vec!["Crew_Navy_JimHawkins".into()]; // engineering 2
    assert!((posts.post_factor(4, "engineering", 0) * 1.125 - 1.10).abs() < 1e-5);
}
#[test]
#[ignore = "needs imported assets"]
fn the_first_mate_stands_in_for_a_missing_helm_and_the_captain_for_missing_engineers() {
    let mut posts = CrewPosts(Default::default());
    posts.0[1] = vec!["Crew_Navy_JimHawkins".into()]; // navigation 7, engineering 2
    posts.0[2] = vec!["Crew_Navy_Gerspach".into()]; // navigation 8
    assert!((posts.post_factor(3, "navigation", 0) * 1.125 - 1.40).abs() < 1e-5);
    assert!((posts.post_factor(4, "engineering", 0) * 1.125 - 1.10).abs() < 1e-5);
}
#[test]
#[ignore = "needs imported assets"]
fn a_leadership_ten_captain_always_lifts_the_crew_and_no_officers_never_do() {
    let mut posts = CrewPosts(Default::default());
    for i in 0..50 {
        assert_eq!(leadership_bonus(crate::scenario::SpawnIndex(i), &posts), 0.0);
    }
    posts.0[1] = vec!["Crew_Navy_Amelia".into()]; // leadership 10
    for i in 0..50 {
        assert!(leadership_bonus(crate::scenario::SpawnIndex(i), &posts) >= 0.1);
    }
}
#[test]
#[ignore = "needs imported assets"]
fn recruitment_spends_once_and_assignment_moves_without_duplication() {
    let mut p = CampaignPoints::default();
    p.total = 100;
    recruit(&mut p, "Crew_Navy_BenH", "Navy").unwrap();
    let paid = p.total;
    assert!(recruit(&mut p, "Crew_Navy_BenH", "Navy").is_err());
    assert_eq!(p.total, paid);
    assert!(recruit(&mut p, "not-a-crew", "Navy").is_err());
    p.outfit.assign("A", 0, 1, "Crew_Navy_BenH").unwrap();
    p.outfit.assign("B", 4, 1, "Crew_Navy_BenH").unwrap();
    assert!(p.outfit.ships["A"].crew[0].is_empty());
    assert_eq!(p.outfit.location("Crew_Navy_BenH"), Some(("B", 4)));
    assert!(p.outfit.assign("C", 0, 0, "Crew_Navy_BenH").is_err());
    assert_eq!(Outfit::from_json(&p.outfit.to_json()), p.outfit);
    assert_eq!(CrewPosts(p.outfit.ships["B"].crew.clone()).skill(4, "engineering"), Some(0.5));
}
#[test]
#[ignore = "needs imported assets"]
fn fixed_banks_are_listed_for_crew_but_cannot_be_swapped() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Torpedo")];
    let all = weapon_banks(&lib, class);
    let swappable = selectable_banks(&lib, class);
    assert!(all.len() > swappable.len(), "the torpedo tubes are listed too");
    let (bank, first) = *all.iter().find(|b| !swappable.contains(b)).unwrap();
    assert!(!weapon_rows(&lib, class, bank, &class.mounts[first].gun, &[], true).iter().any(|_| true), "nothing replaces a fixed bank");
}

#[test]
#[ignore = "needs imported assets"]
fn bank_purchase_is_atomic_and_matches_mount_types_not_weapon_families() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let mount = class.mounts.iter().find(|m| family(&m.gun) == "Gun_CannonBall").unwrap();
    let gun = "Gun_Carronade_Med";
    let cost = bank_cost(&lib, class, mount.bank, gun).unwrap();
    let mut p = CampaignPoints::default();
    p.total = cost.saturating_sub(1);
    if cost > 0 {
        assert!(upgrade(&mut p, &lib, class, "A", mount.bank, gun).is_err());
    }
    assert!(p.outfit.ships.is_empty());
    p.total = cost;
    upgrade(&mut p, &lib, class, "A", mount.bank, gun).unwrap();
    assert_eq!(p.total, 0);
    assert_eq!(p.outfit.ships["A"].banks[&mount.bank], gun);
    assert!(upgrade(&mut p, &lib, class, "A", mount.bank, gun).is_err());
    assert!(bank_cost(&lib, class, mount.bank, "Gun_Harpoon_Light").is_none());
    assert!(bank_compatible(&lib, class, mount.bank, "Gun_GravCharge_Med"));
    assert!(!bank_compatible(&lib, class, mount.bank, "Gun_CannonBall_Heavy"));
    assert!(!bank_compatible(&lib, class, mount.bank, "Gun_Lancer_PD_Med"));
    let fixed = class.mounts.iter().find(|m| lib.guns[&m.gun].point_defense).unwrap();
    assert!(!bank_compatible(&lib, class, fixed.bank, "Gun_Lancer_Med"));
    assert!(weapon_rows(&lib, class, mount.bank, &mount.gun, &[], false).iter().any(|(_, a)| *a == Action::Upgrade("Gun_Carronade_Med".into())));
}
/// A mod gun on a non-selectable mount is built into its ship's hull: no retail ship can fit it.
#[test]
#[ignore = "needs imported assets"]
fn a_built_in_mod_gun_fits_no_other_ship() {
    let mut lib = crate::testutil::lib();
    let gun = serde_json::json!({
        "MuzzleSpeed": 5000.0, "TimeBetweenBursts": 9.0, "BulletsPerBurst": 1, "DuringBurstReloadTime": 0.0,
        "MaximumRange_Range": 380.0, "LongRange_Range": 280.0, "EffectiveRange_Range": 150.0, "BulletAffectedByGravity": false,
        "HorizontalRotationSpeed": 0.35, "VerticalMinAngle": -0.12, "VerticalMaxAngle": 0.3, "VerticalRotationSpeed": 0.5,
        "MuzzleFlashEffect": "PlasmaCannon_Heavy_Muzzle", "MaximumRange_AccuracyDeviation": 0.01, "LongRange_AccuracyDeviation": 0.006,
        "EffectiveRange_AccuracyDeviation": 0.003, "BulletTypeName_Primary": "Bullet_Mod_Beam", "Is PointDefense Gun": false,
        "Is TorpedoLauncher Gun": false, "SoundName": "Weapon_Mod_Beam", "SoundVolume": 1.0, "SoundMaxDistance": 700.0, "LobAngle": 0.0,
        "Is Lobbing Gun": false, "Can Be Fired While Cloaked": false, "Victory Point Cost": 16, "Exclusion Race": "None",
        "Mount Type": "Non-Selectable Heavy Mount", "EffectiveRange_RicochetFactor": -100.0, "LongRange_RicochetFactor": -100.0,
        "MaximumRange_RicochetFactor": -100.0,
        "beam": {"charge": 2.0, "duration": 3.0, "tick": 0.25, "ramp": 0.6, "max_power": 2.8, "width": 0.32, "color": [0.45, 1.6, 2.2]},
        "visual": {"pivot": [0.0, 0.0, 0.4], "muzzles": [[0.0, 4.4, 0.4]]}
    });
    lib.guns.insert("Gun_Mod_Beam".into(), crate::data::gun_def(&gun));
    for class in &lib.classes {
        for (bank, _) in weapon_banks(&lib, class) {
            assert!(!bank_compatible(&lib, class, bank, "Gun_Mod_Beam"), "{} bank {bank}", class.name);
        }
    }
    let beam = &lib.guns["Gun_Mod_Beam"];
    assert!(beam.mount_type.as_deref().is_some_and(|t| t.contains("Non-Selectable") && t.contains("Heavy")), "fixed, and still counted as a heavy mount");
}
/// The one apply step (#939 step 4): the campaign roster writes the human's ship's record, and the record becomes posts, handling,
/// boarding crews and guns; a lobby record goes through the same step; a generic record seats its level's crew.
#[test]
#[ignore = "needs imported assets"]
fn crew_and_arms_records_become_posts_handling_and_guns_without_resetting_casualties() {
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_asset::<bevy::world_serialization::WorldAsset>()
        .add_systems(Update, (campaign_records, apply).chain());
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let mission = crate::campaign::CampaignRun { mission: "mission03".into(), ship: None };
    let ms = crate::campaign::MissionShip { id: 77, name: "test".into(), ..default() };
    let key = ship_key(&lib.classes[class], &ms);
    let index = lib.classes[class].mounts.iter().position(|m| m.gun == "Gun_CannonBall_Med").unwrap();
    let bank = lib.classes[class].mounts[index].bank;
    let boardable = crate::boarding::Boardable::ship(&lib.classes[class].name, crate::boarding::Skill::Green, true);
    let original_strength = boardable.strength.defend;
    let ship = app
        .world_mut()
        .spawn((crate::Ship { heading: 0.0, ..crate::Ship::new(class, crate::Side::Player) }, crate::combat::Health::new(&lib.classes[class]), ms, boardable, CrewArms::default()))
        .id();
    let guns = crate::combat::spawn_guns(&mut app.world_mut().commands(), &assets, &lib, ship, class);
    app.world_mut().entity_mut(ship).insert(guns);
    app.world_mut().flush();
    let old_roots: Vec<_> = app.world().get::<Children>(ship).unwrap().iter().collect();
    let mut points = CampaignPoints::default();
    points.outfit.hired.push("Crew_Navy_BenH".into());
    let fit = points.outfit.ships.entry(key).or_default();
    fit.crew[4].push("Crew_Navy_BenH".into());
    fit.banks.insert(bank, "Gun_Carronade_Med".into());
    app.insert_resource(lib).insert_resource(points).insert_resource(mission);
    app.update();
    assert_eq!(app.world().get::<crate::combat::GunStates>(ship).unwrap().gun(index), "Gun_Carronade_Med");
    assert_eq!(app.world().get::<CrewPosts>(ship).unwrap().skill(4, "engineering"), Some(0.5));
    assert!(app.world().get::<crate::boarding::Boardable>(ship).unwrap().strength.defend > original_strength);
    assert_eq!(app.world().get::<Children>(ship).unwrap().len(), old_roots.len(), "replacement must not leak old gun hierarchies");
    app.world_mut().get_mut::<crate::boarding::Boardable>(ship).unwrap().strength.defend -= 1;
    let hurt = app.world().get::<crate::boarding::Boardable>(ship).unwrap().strength.defend;
    app.world_mut().resource_mut::<CampaignPoints>().set_changed();
    app.update();
    assert_eq!(app.world().get::<crate::boarding::Boardable>(ship).unwrap().strength.defend, hurt, "an unchanged record must not heal boarding casualties");
    // A lobby record (no campaign) goes through the same step, without a campaign run or campaign transaction.
    app.world_mut().remove_resource::<crate::campaign::CampaignRun>();
    let balance = app.world().resource::<CampaignPoints>().total;
    let mut crew: [Vec<String>; 8] = default();
    crew[4].push("Crew_Navy_BenH".into());
    app.world_mut().entity_mut(ship).insert(CrewArms { crew, banks: BTreeMap::from([(bank, "Gun_GravCharge_Med".into())]), generic: None });
    app.update();
    assert_eq!(app.world().get::<crate::combat::GunStates>(ship).unwrap().gun(index), "Gun_GravCharge_Med");
    assert_eq!(app.world().resource::<CampaignPoints>().total, balance);
    assert_eq!(app.world().get::<CrewPosts>(ship).unwrap().skill(4, "engineering"), Some(0.5));
    let caps = crate::boarding::counts("Ship_Navy_Cutter");
    let want = app.world().get::<CrewPosts>(ship).unwrap().handling(&caps);
    let s = app.world().get::<crate::Ship>(ship).unwrap();
    assert_eq!((s.crew_speed, s.crew_turn), want, "handling from the posts");
    // A Setup Ship's generic crew: its level's crewman in every slot, the level's handling and sight, stock guns.
    app.world_mut().entity_mut(ship).insert(CrewArms::generic(crate::boarding::Skill::Elite));
    app.update();
    assert_eq!(app.world().get::<CrewPosts>(ship).unwrap().0[1], vec!["Crew_General_Navy_Elite".to_string()]);
    assert_eq!(app.world().get::<crate::Ship>(ship).unwrap().crew_speed, crate::boarding::Skill::Elite.handling());
    assert_eq!(app.world().get::<crate::environment::ScanFactor>(ship).unwrap().0, crate::boarding::Skill::Elite.scan());
    assert_eq!(app.world().get::<crate::combat::GunStates>(ship).unwrap().gun(index), "Gun_CannonBall_Med");
}

/// The campaign roster gives each of the human's ships its own entry, an empty record when it has none; a computer's ship and a ship with
/// a generic crew keep theirs (#939 step 4: no roster-wide fallback).
#[test]
#[ignore = "needs imported assets"]
fn the_campaign_roster_writes_only_the_humans_records() {
    let mut app = App::new();
    app.add_systems(Update, campaign_records);
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let ships = [
        (crate::Side::Player, CrewArms::default()),
        (crate::Side::Player, CrewArms { banks: BTreeMap::from([(3, "Gun_X".into())]), ..default() }),
        (crate::Side::Player, CrewArms::generic(crate::boarding::Skill::Green)),
        (crate::Side::Enemy, CrewArms::generic(crate::boarding::Skill::Elite)),
    ];
    let ids: Vec<Entity> = (1..)
        .zip(ships)
        .map(|(id, (side, record))| {
            let ms = crate::campaign::MissionShip { id, name: format!("s{id}"), ..default() };
            app.world_mut().spawn((crate::Ship::new(class, side), crate::combat::Health::new(&lib.classes[class]), ms, record)).id()
        })
        .collect();
    let [named, unlisted, captured, foe] = ids[..] else { unreachable!() };
    let mut points = CampaignPoints::default();
    points.outfit.hired.push("Crew_Navy_BenH".into());
    let fit = points.outfit.ships.entry("Ship_Navy_Cutter:s1".into()).or_default();
    fit.crew[0] = vec!["Crew_Navy_BenH".into(), "Crew_Navy_Unhired".into()];
    fit.crew[1] = vec![DEFAULT_CREWMAN.into()];
    fit.banks.insert(5, "Gun_Y".into());
    app.insert_resource(lib).insert_resource(points).insert_resource(crate::campaign::CampaignRun { mission: "mission03".into(), ship: None });
    app.update();
    let record = |e| app.world().get::<CrewArms>(e).unwrap().clone();
    let r = record(named);
    assert_eq!((r.crew[0].clone(), r.banks.get(&5).cloned()), (vec!["Crew_Navy_BenH".to_string()], Some("Gun_Y".to_string())), "only hired crew");
    assert_eq!(r.crew[1], [DEFAULT_CREWMAN], "and the default hand, never hired");
    assert_eq!(record(unlisted), CrewArms::default(), "no entry: an empty record");
    assert_eq!(record(captured), CrewArms::generic(crate::boarding::Skill::Green), "a generic crew stays");
    assert_eq!(record(foe), CrewArms::generic(crate::boarding::Skill::Elite), "a computer's ship is not the roster's");
}

#[test]
#[ignore = "needs imported assets"]
fn roster_lists_the_races_crew_with_costs_and_sorts() {
    let navy = roster("Navy", 0);
    assert!(navy.len() > 10 && navy.iter().all(|id| member(id).and_then(|m| m.race.as_deref()) == Some("Navy")));
    assert!(navy.windows(2).all(|w| name(&w[0]) <= name(&w[1])), "sorted by name");
    let dear = roster("Navy", 1);
    assert!(dear.windows(2).all(|w| crew_points(&w[0]) >= crew_points(&w[1])), "Victory Points sort: dearest first");
    let gunners = roster("Navy", 3);
    assert!(gunners.windows(2).all(|w| ability(&w[0], "gunnery").unwrap_or(0.0) >= ability(&w[1], "gunnery").unwrap_or(0.0)));
    assert_eq!(crew_detail(&navy[0]).lines.len(), 8, "seven skills and the best post");
}

#[test]
fn selecting_a_post_sorts_the_roster_by_its_skill() {
    let want = ["Gunnery", "Leadership", "Leadership", "Navigation", "Engineering", "Rigging", "Combat", "Spotting"];
    for (role, skill) in want.iter().enumerate() {
        assert_eq!(SORTS[sort_for_post(role)], *skill, "{}", ROLES[role]);
    }
}

#[test]
#[ignore = "needs imported assets"]
fn a_roster_click_seats_the_member_within_the_points_and_a_right_click_returns_them() {
    let navy = roster("Navy", 3); // gunnery first
    let id = navy[0].clone();
    let price = i64::from(crew_points(&id));
    let mut crew: [Vec<String>; 8] = Default::default();
    let broke = place_crew(&mut crew, "Ship_Navy_Frigate", id.clone(), 0, None, price - 1);
    assert_eq!(broke, "You do not have enough victory points.");
    assert!(crew[0].is_empty(), "a refused hire seats nobody");
    assert_eq!(place_crew(&mut crew, "Ship_Navy_Frigate", id.clone(), 0, None, price), "");
    assert_eq!(crew[0].len(), 1);
    assert_eq!(crew[0][0], id);
    assert_eq!(unpost(&mut crew, 0, 0), Some(id));
    assert!(crew[0].is_empty());
    assert_eq!(unpost(&mut crew, 0, 0), None, "nothing on that seat");
}

#[test]
#[ignore = "needs imported assets"]
fn a_double_click_seats_the_member_on_the_first_free_post_for_their_best_skill() {
    let id = roster("Navy", 3)[0].clone();
    let mut crew: [Vec<String>; 8] = Default::default();
    let post = auto_post(&crew, "Ship_Navy_Frigate", &id).expect("a free post");
    let top = SKILLS.iter().filter_map(|k| ability(&id, k)).fold(0.0, f32::max);
    assert_eq!(ability(&id, SKILLS[post]), Some(top), "the post rates their best skill");
    assert_eq!(best_post(&id), Some(ROLES[post]), "the info panel names the same post");
    // Once every seat of that skill is taken, no post suits.
    let caps = crate::boarding::counts("Ship_Navy_Frigate");
    for r in (0..8).filter(|&r| SKILLS[r] == SKILLS[post]) {
        crew[r] = vec!["x".into(); caps[r] as usize];
    }
    assert_eq!(auto_post(&crew, "Ship_Navy_Frigate", &id), None);
}

#[test]
fn price_changes_read_signed() {
    assert_eq!((signed(8), signed(-8), signed(0)), ("+8".to_string(), "-8".to_string(), "0".to_string()));
}

/// A class with a gun that fits at least two of its banks, and that gun.
#[cfg(test)]
fn class_with_twin_banks(lib: &Library) -> (usize, String) {
    for (ci, class) in lib.classes.iter().enumerate() {
        for gun in lib.guns.keys() {
            if banks_for(lib, class, gun).len() >= 2 && class.mounts.iter().all(|m| lib.guns.contains_key(&m.gun)) {
                return (ci, gun.clone());
            }
        }
    }
    panic!("no class has two banks of one mount type");
}

#[test]
#[ignore = "needs imported assets"]
fn fitting_every_bank_of_a_mount_type_is_all_or_nothing_against_the_points() {
    let lib = crate::testutil::lib();
    let (ci, gun) = class_with_twin_banks(&lib);
    let class = &lib.classes[ci];
    let targets = banks_for(&lib, class, &gun);
    let need: i64 = targets.iter().map(|&t| bank_delta(&lib, class, &BTreeMap::new(), t, &gun).unwrap()).sum();
    let mut fit = BTreeMap::new();
    assert_eq!(fit_guns(&lib, class, &mut fit, &targets, &gun, need - 1), Err(FitError::NotEnough));
    assert!(fit.is_empty(), "a refused fit changes no bank");
    assert_eq!(fit_guns(&lib, class, &mut fit, &targets, &gun, need), Ok(need));
    assert!(targets.iter().all(|(b, _)| fit.get(b) == Some(&gun)), "every bank got the gun");
    // Fitting it again changes nothing and costs nothing.
    assert_eq!(fit_guns(&lib, class, &mut fit, &targets, &gun, 0), Ok(0));
    assert_eq!(fit_guns(&lib, class, &mut fit, &[], &gun, 0), Err(FitError::WrongMount), "no bank takes it");
}

#[test]
#[ignore = "needs imported assets"]
fn the_price_change_is_the_difference_times_the_guns_in_the_bank() {
    let lib = crate::testutil::lib();
    let (ci, gun) = class_with_twin_banks(&lib);
    let class = &lib.classes[ci];
    let target = banks_for(&lib, class, &gun)[0];
    let stock = &class.mounts[target.1].gun;
    let guns = class.mounts.iter().filter(|m| m.bank == target.0).count() as i64;
    let (a, b) = (i64::from(lib.guns[&gun].points.unwrap_or(0)), i64::from(lib.guns[stock].points.unwrap_or(0)));
    assert_eq!(bank_delta(&lib, class, &BTreeMap::new(), target, &gun), Some((a - b) * guns));
    assert_eq!(bank_delta(&lib, class, &BTreeMap::new(), target, stock), Some(0));
}
#[test]
fn navigation_actions_move_only_the_choice() {
    let mut c = Choice { ship: 1, post: 3, page: 2, post_picked: true, message: "x".into(), ..default() };
    assert!(navigate(&mut c, &Action::Ship(1), 3, 0));
    assert_eq!((c.ship, c.post, c.page, c.post_picked), (2, 0, 0, false));
    assert!(navigate(&mut c, &Action::Ship(1), 3, 0), "the ship list wraps");
    assert_eq!(c.ship, 0);
    assert!(navigate(&mut c, &Action::Post(-1), 3, 4));
    assert_eq!(c.post, 3, "the post list wraps backwards");
    assert!(navigate(&mut c, &Action::Page(-5), 3, 4));
    assert_eq!(c.page, 0, "a page never goes below the first");
    assert!(navigate(&mut c, &Action::Tab, 3, 4));
    assert!(c.arms && c.message.is_empty());
    assert!(navigate(&mut c, &Action::SelectShip(9), 3, 4));
    assert_eq!(c.ship, 2, "a picked ship is clamped to the fleet");
    assert!(!navigate(&mut c, &Action::Sort, 3, 4), "other actions are not navigation");
}

/// Campaign: Jim and Onyx stand alone at the command ship's captain and first-mate posts whatever was saved; a slot they leave holds
/// the Navy default hand, the captain they replace leaves `hired` unpaid, and the rest of every fit carries over (docs/re/crew.md).
#[test]
fn the_command_ship_is_always_captained_by_jim_with_onyx_as_first_mate() {
    let mut saved = Outfit { hired: vec!["Crew_Navy_BenH".into(), "Crew_Navy_Unhired".into()], ..default() };
    saved.ships.entry("old".into()).or_default().crew[1] = vec!["Crew_Navy_JimHawkins".into()];
    saved.ships.entry("old".into()).or_default().crew[2] = vec!["Crew_Navy_Onyx".into()];
    saved.ships.entry("old".into()).or_default().crew[0] = vec!["Crew_Navy_Unhired".into()];
    saved.ships.entry("new".into()).or_default().crew[1] = vec!["Crew_Navy_BenH".into()];
    let pinned = saved.pinned(Some("new"));
    assert_eq!(pinned.ships["new"].crew[1], ["Crew_Navy_JimHawkins"], "Jim captains");
    assert_eq!(pinned.ships["new"].crew[2], ["Crew_Navy_Onyx"]);
    assert!(!pinned.hired.iter().any(|c| c == "Crew_Navy_BenH"), "the captain Jim replaces goes back to the pool unpaid");
    assert_eq!(pinned.ships["old"].crew[1], [DEFAULT_CREWMAN], "the slots they leave hold the default hand");
    assert_eq!(pinned.ships["old"].crew[2], [DEFAULT_CREWMAN]);
    assert_eq!(pinned.ships["old"].crew[0], ["Crew_Navy_Unhired"], "other posts carry over");
    assert!(pinned.hired.iter().any(|c| c == "Crew_Navy_JimHawkins") && pinned.hired.iter().any(|c| c == "Crew_Navy_Onyx"));
    assert!(!pinned.hired.iter().any(|c| c == DEFAULT_CREWMAN), "the default hand is never hired");
    let mut old_save = saved.clone();
    old_save.hired.push(DEFAULT_CREWMAN.into());
    assert!(!old_save.pinned(Some("new")).hired.iter().any(|c| c == DEFAULT_CREWMAN), "not even from an older save");
    assert_eq!(pinned.pinned(Some("new")), pinned, "pinning twice changes nothing");
    assert!(!saved.pinned(None).ships.values().any(|f| f.crew.iter().flatten().any(|c| is_command_crew(c))), "no command ship: neither serves");
}

/// Jim on an escort's captain post: the pin seats him on the command ship and the escort's captain post holds the default hand.
#[test]
fn jim_leaves_an_escort_s_captain_post_to_the_default_hand() {
    let mut saved = Outfit::default();
    saved.ships.entry("escort".into()).or_default().crew[1] = vec!["Crew_Navy_JimHawkins".into()];
    let pinned = saved.pinned(Some("command"));
    assert_eq!(pinned.ships["escort"].crew[1], [DEFAULT_CREWMAN]);
    assert_eq!(pinned.ships["command"].crew[1], ["Crew_Navy_JimHawkins"]);
}

/// A hired captain on the new command ship is displaced by the pin: the points do not move and he is no longer hired.
#[test]
fn a_captain_the_pin_displaces_loses_his_cost() {
    let mut points = CampaignPoints::default();
    points.total = 40;
    points.outfit.hired.push("Crew_Navy_BenH".into());
    points.outfit.ships.entry("command".into()).or_default().crew[1] = vec!["Crew_Navy_BenH".into()];
    points.outfit = points.outfit.pinned(Some("command"));
    assert_eq!(points.total, 40, "no refund");
    assert!(!points.outfit.hired.iter().any(|c| c == "Crew_Navy_BenH"));
    assert!(points.outfit.location("Crew_Navy_BenH").is_none(), "and he sits nowhere");
}

/// A hire takes the default hand's seat, and the default hand is never offered or hired.
#[test]
fn a_hire_takes_the_default_hand_s_seat() {
    let mut outfit = Outfit { hired: vec!["Crew_Navy_BenH".into()], ..default() };
    outfit.ships.entry("escort".into()).or_default().crew[1] = vec![DEFAULT_CREWMAN.into()];
    outfit.assign("escort", 1, 1, "Crew_Navy_BenH").unwrap();
    assert_eq!(outfit.ships["escort"].crew[1], ["Crew_Navy_BenH"]);
    outfit.ships.entry("other".into()).or_default().crew[1] = vec![DEFAULT_CREWMAN.into(), DEFAULT_CREWMAN.into()];
    outfit.assign("other", 1, 1, "Crew_Navy_BenH").unwrap();
    assert_eq!(outfit.ships["other"].crew[1], ["Crew_Navy_BenH"], "every hand over the post's capacity gives way");
    let mut points = CampaignPoints::default();
    points.total = 40;
    assert!(recruit(&mut points, DEFAULT_CREWMAN, "Navy").is_err());
    assert!(points.outfit.hired.is_empty() && points.total == 40);
}

/// The screen refuses to move Jim or Onyx, or to hire onto their posts, without a word and without a change.
#[test]
#[ignore = "needs imported assets"]
fn a_refused_change_to_the_command_crew_returns_no_message() {
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let ship = crate::Ship::new(class, crate::Side::Player);
    let health = crate::combat::Health::new(&lib.classes[class]);
    let ms = crate::campaign::MissionShip { id: 1, name: "s1".into(), ..default() };
    let fleet = [(Entity::PLACEHOLDER, &ship, &health, &ms)];
    let key = ship_key(&lib.classes[class], &ms);
    let mut points = CampaignPoints::default();
    points.total = 40;
    points.outfit.hired.push("Crew_Navy_BenH".into());
    points.outfit = points.outfit.pinned(Some(&key));
    let before = points.outfit.clone();
    for (post, action) in [(1, Action::Reserve("Crew_Navy_JimHawkins".into())), (2, Action::Assign("Crew_Navy_Onyx".into())), (1, Action::Assign("Crew_Navy_BenH".into()))] {
        let mut choice = Choice { post, ..default() };
        // Ok and no change: the screen then writes an empty message (`screen`)
        assert_eq!(campaign_action(action, &mut points, &lib, &fleet, Some(&key), &mut choice), Ok(()));
        assert_eq!((&points.outfit, points.total), (&before, 40), "nothing changes");
    }
}

/// Not retail: the Arms list's table columns and the selected bank's line come from the gun and bullet data. Asset-free.
#[test]
fn the_arms_table_and_bank_line_read_the_weapon_data() {
    use super::view::{bank_note, mount_size, weapon_columns};
    let gun = |name: &str, mount: &str| {
        crate::data::gun_from_value(
            name,
            serde_json::json!({
                "BulletsPerBurst": 1, "BulletAffectedByGravity": false, "BulletTypeName_Primary": "Bullet_X",
                "EffectiveRange_Range": 300.0, "LongRange_Range": 600.0, "MaximumRange_Range": 900.0,
                "EffectiveRange_AccuracyDeviation": 0.2, "LongRange_AccuracyDeviation": 0.4, "MaximumRange_AccuracyDeviation": 0.8,
                "MuzzleSpeed": 100.0, "TimeBetweenBursts": 5.0, "DuringBurstReloadTime": 0.1, "HorizontalRotationSpeed": 1.0,
                "VerticalRotationSpeed": 1.0, "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.0, "Mount Type": mount,
                "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
            }),
        )
        .unwrap()
    };
    let bullet = crate::data::bullet_def(&serde_json::json!({
        "lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {}, "damage": {"Wood": [10, 24, 0, 0, 0], "Metal": [5, 30, 0, 0, 0]}
    }));
    let mut class = crate::fixed_tests::synthetic_class();
    let mount = |gun: &str, bank| crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: 1.0, gun: gun.into(), bank, parent: None };
    class.mounts = vec![mount("Gun_Light_Cannon", 5), mount("Gun_Fixed", 7)];
    let lib = Library {
        classes: vec![],
        guns: [("Gun_Light_Cannon".to_string(), gun("Gun_Light_Cannon", "Medium  Mount")), ("Gun_Fixed".to_string(), gun("Gun_Fixed", "Non-Selectable Heavy Mount"))].into(),
        bullets: [("Bullet_X".to_string(), bullet)].into(),
        names: default(),
        clips: default(),
    };
    assert_eq!(weapon_columns(&lib, "Gun_Light_Cannon"), ("900".to_string(), "30".to_string()), "maximum range, most damage of any material");
    assert_eq!(weapon_columns(&lib, "Gun_Unknown"), ("-".to_string(), "-".to_string()));
    assert_eq!((mount_size(&lib, &class, 5), mount_size(&lib, &class, 7), mount_size(&lib, &class, 9)), ("Medium", "Fixed", ""));
    assert_eq!(bank_note(&lib, &class, 5, "Gun_Light_Cannon", None), "Bank 5 · Medium · Light Cannon");
    assert_eq!(bank_note(&lib, &class, 5, "Gun_Light_Cannon", Some("Gun_Fixed")), "Bank 5 · Medium · Light Cannon → Fixed");
    assert_eq!(bank_note(&lib, &class, 5, "Gun_Light_Cannon", Some("Gun_Light_Cannon")), "Bank 5 · Medium · Light Cannon", "carrying the fitted gun");
}

/// A mission's Crew and Arms screens offer its own authored lists (mission 3: 11 crew, 11 guns); a mission with neither leaves the
/// campaign's lists alone (#290). Asset-free.
#[test]
fn the_screens_offer_the_missions_own_lists() {
    let data = serde_json::json!({"crew_pool": ["Crew_A", "Crew_B"], "arms_pool": ["Gun_X"]});
    assert_eq!(super::mission_pools(&data), Some((vec!["Crew_A".to_string(), "Crew_B".to_string()], vec!["Gun_X".to_string()])));
    assert_eq!(super::mission_pools(&serde_json::json!({"crew_pool": [], "arms_pool": []})), None);
    assert_eq!(super::mission_pools(&serde_json::json!({})), None);
    // What is offered is what the screens list, but it is not the roster.
    let mut p = CampaignPoints::default();
    p.offer = super::mission_pools(&data);
    assert_eq!((p.offered_crew(), p.offered_arms()), (&["Crew_A".to_string(), "Crew_B".to_string()][..], &["Gun_X".to_string()][..]));
    assert!(p.crew.is_empty(), "offering crew hires nobody");
    let mut legacy = CampaignPoints::default();
    legacy.crew = vec!["Crew_C".into()];
    assert_eq!(legacy.offered_crew(), ["Crew_C".to_string()], "no mission offer: the availability list");
}

/// #939: Auto Assign is live on the lobby's Crew & Arms screens and off on a campaign map's (the original turns it off there); the
/// shared screen model says which, the view only draws it.
#[test]
#[ignore = "needs imported assets"]
fn auto_assign_is_off_on_the_campaign_screen_only() {
    let lib = crate::testutil::lib();
    let mut sk = crate::menu::Skirmish {
        maps: crate::menu::skirmish_maps(),
        fleet_size: crate::menu::FLEET_SIZE.default as usize,
        victory_limit: crate::menu::VICTORY_LIMIT.default,
        ..default()
    };
    assert!(sk.select_map("red_rover"), "an open map with the fleet type set by the team");
    crate::menu::auto_assign(&mut sk, &lib);
    let slot = sk.slots.iter().find(|s| s.kind == crate::menu::Kind::Human).expect("a human row").clone();
    let lobby = skirmish_screen_model(&sk, &slot, &lib, &mut Choice::default(), &None, 0, false, 0);
    assert!(lobby.fit.expect("the fleet has ships").auto_assign, "the lobby's screen offers Auto Assign");
    let class = lib.index("Ship_Navy_Frigate");
    let (ship, health) = (crate::Ship::new(class, crate::Side::Player), crate::combat::Health::new(&lib.classes[class]));
    let ms = crate::campaign::MissionShip { id: 1, name: "test".into(), ..default() };
    let fleet = [(Entity::PLACEHOLDER, &ship, &health, &ms)];
    let campaign = campaign_screen_model(&CampaignPoints::default(), &lib, &fleet, &mut Choice::default());
    assert!(!campaign.fit.expect("one surviving ship").auto_assign, "a campaign map's screen has Auto Assign off");
}

/// A joined machine's Crew & Arms screens show and edit its own fleet. The first human row, which they took before, is the host's:
/// the guest was shown the host's ships, and its edits went to a row the host's next lobby put back.
#[test]
#[allow(deprecated)] // Interaction, see pointer.rs
fn a_guest_in_a_network_lobby_outfits_its_own_fleet_not_the_hosts() {
    use crate::menu::{Kind, Screen, Skirmish, Slot};
    let (hull, guest_hull) = ("Ship_Navy_Frigate", "Ship_Procyon_Cruiser");
    let lib =
        Library { classes: vec![crate::data::Class::bare(hull), crate::data::Class::bare(guest_hull)], guns: default(), bullets: default(), names: default(), clips: default() };
    let row = |player, fleet: &[&str]| {
        let mut s = Slot {
            player,
            name: format!("p{player}"),
            kind: Kind::Human,
            race: crate::scenario::Race::Unchosen,
            team: player as i32,
            flag: 0,
            fleet: vec![],
            weapons: vec![],
            names: vec![],
            crew: vec![],
        };
        for ship in fleet {
            s.push_ship(ship);
            let ship = s.fleet.len() - 1;
            s.crew_mut(ship)[1] = vec![format!("captain_{player}")];
        }
        s
    };
    let sk = Skirmish { slots: vec![row(0, &[hull; 5]), row(1, &[guest_hull])], seat: Some(1), arms_open: true, victory_limit: 1000, fleet_size: 10, ..default() };
    let hosts = sk.slots[0].clone();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
        .insert_state(Screen::Fleet)
        .insert_resource(sk)
        .insert_resource(lib)
        .init_resource::<ScreenModel>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<crate::menu::ScrollTo>()
        .add_message::<bevy::input::mouse::MouseWheel>()
        .add_systems(Update, skirmish_screen);
    app.update();
    let shown = |app: &App| app.world().resource::<ScreenModel>().fit.as_ref().expect("the fleet has a ship").fleet.clone();
    assert_eq!(shown(&app), [1], "the guest's own ship, not the host's");

    // Right-click on the captain's face sends them back to the roster.
    app.world_mut().spawn((Action::PostFace(1, 0), Interaction::Hovered));
    app.world_mut().resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
    app.update();
    let sk = app.world().resource::<Skirmish>();
    assert!(sk.slots[1].crew[0][1].is_empty(), "the edit lands on the guest's ship");
    assert_eq!(sk.slots[0], hosts, "the host's fleet is untouched");
}
