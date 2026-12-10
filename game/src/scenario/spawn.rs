//! Spawning a battle: ships, map scenery, fleets, bases and the test arena.
use super::*;
use crate::scenario::Race;
use bevy::math::ops;

/// Names ships that no script names: a random not-yet-used entry of the ship type's pool, as open maps do (WOT 'Available Unique
/// Ship Name'); a used-up pool repeats names. PROVISIONAL: the original's selection (and its uniqueness scope) is unknown.
pub struct Namer {
    pub used: std::collections::HashSet<String>,
    pub seed: u64,
}

impl Namer {
    #[expect(clippy::new_without_default, reason = "time-seeded: a `Default` would hide the randomness")]
    pub fn new() -> Self {
        Namer { used: Default::default(), seed: crate::clock_seed() | 1 }
    }
    pub fn pick(&mut self, lib: &Library, class: &str) -> Option<String> {
        let pool = lib.names.get(class)?;
        let free: Vec<&String> = pool.iter().filter(|n| !self.used.contains(*n)).collect();
        let list = if free.is_empty() { pool.iter().collect() } else { free };
        if list.is_empty() {
            return None;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        let n = list[(self.seed % list.len() as u64) as usize].clone();
        self.used.insert(n.clone());
        Some(n)
    }
}

/// The colour of the map player that owns a ship (`players[].color` of the map): its name banner is tinted with it, and the
/// roster lists the player's name in it.
#[derive(Component, Clone, Copy)]
pub struct PlayerColor(pub Color);

/// A skirmish ship's map identity for the end rules: the world-object id the map gave it (historical maps) and the side it started on.
#[derive(Component, Clone, Copy)]
pub struct MapObject {
    pub id: Option<i64>,
    pub start: Side,
}

/// The fleet type a base or player name stands for: "navybase", "proc base", "Piratebase",
/// `Base_Grant`... PROVISIONAL: read from the retail names, the TWT carries no explicit owner side.
pub fn faction(name: &str) -> Option<Race> {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["pirate", "privateer"]) {
        Some(Race::Pirate)
    } else if has(&["proc"]) {
        Some(Race::Procyon)
    } else if has(&["navy", "grant", "montgomery", "shipyard", "port", "regina"]) {
        Some(Race::Navy)
    } else {
        None
    }
}

pub fn spawn_ship(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &fx::FxLib, name: &str, side: Side, pos: Vec3, heading: f32, label: Option<String>) -> Entity {
    let ci = lib.index(name);
    let class = &lib.classes[ci];
    let mut e = commands.spawn((
        Scenario,
        Ship { heading, ..Ship::new(ci, side) },
        Health::new(class),
        collision::Drift::default(),
        combat::DamageFx::new(class),
        combat::Fires::default(),
        // A ship no Setup Ship touches (a lobby-built fleet's) can be boarded; a map-placed ship takes its Setup Ship (`setup`).
        boarding::Boardable::ship(&class.name, boarding::Skill::Average, true),
        WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(class.glb.clone()))),
        Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)),
    ));
    if let Some(label) = label {
        e.insert(ShipName(label));
    }
    // Tenders carry dock points on every map type (skirmish, historical, campaign).
    let docks: crate::docking::Docks = crate::docking::ship_docks(name).map(|d| (name.to_string(), d)).into_iter().collect();
    if let Some(d) = crate::docking::dockable_for(&docks, name) {
        e.insert(d);
    }
    let id = e.id();
    let guns = combat::spawn_guns(commands, assets, lib, id, ci);
    commands.entity(id).insert(guns);
    combat::spawn_engines(commands, fxl, lib, id, ci, Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(heading)));
    id
}

/// The crew of a ship placed without one (`class` is its ship class). A human's (or a lobby-built computer fleet's) ship has every post
/// held by the rating-1 hand, which still gives the lookout factor 1.125 (retail saves). A computer's pre-placed ship has the measured
/// crewed handling factor. Map ships and ships the rules spawn (`OP Spawn Ship`) get it alike.
pub fn uncrewed(commands: &mut Commands, e: Entity, class: &str, human: bool) {
    if human {
        let scan = crate::crew_arms::CrewPosts(Default::default()).scan(&crate::boarding::counts(class));
        commands.entity(e).insert(crate::environment::ScanFactor(scan));
    } else {
        commands.entity(e).entry::<Ship>().and_modify(|mut s| (s.crew_speed, s.crew_turn) = (ship::COMPUTER_CREW, ship::COMPUTER_CREW));
        // PROVISIONAL: the crew factor matching the measured speed (Average-to-Elite, retail save scale)
        commands.entity(e).insert(crate::environment::ScanFactor(1.35));
    }
}

/// Game axes (x starboard, y forward, z up) to Bevy (x, z, -y), as in the GLB export.
/// Missing components read as 0 (`data::conv_v` is the strict form for ship data).
pub fn game_to_bevy(v: &serde_json::Value) -> Vec3 {
    let f = |i: usize| v[i].as_f64().unwrap_or(0.0) as f32;
    data::conv(f(0), f(1), f(2))
}

/// Whether the map's islands play their own sounds: an island does only when its type has one and the map's "Islands Make Sounds"
/// allows it (on unless the map says otherwise; off only in missions 7 and 8; docs/re/sound.md).
fn islands_make_sounds(map: &serde_json::Value) -> bool {
    map["islands_make_sounds"].as_bool().unwrap_or(true)
}

/// The map's scenery (`objects`): models with their collision bodies, dock points, island sounds, black holes and asteroids.
/// Returns the objects with an id (candidates for rule-addressable bases).
fn spawn_map_objects(
    commands: &mut Commands,
    assets: &AssetServer,
    fxl: &fx::FxLib,
    shapes: &collision::Shapes,
    asteroids: &data::AsteroidDefs,
    map: &serde_json::Value,
) -> Vec<(Entity, serde_json::Value)> {
    let mut bases = vec![];
    let docks = crate::docking::load_docks();
    let scenery = load_scenery();
    let island_sounds = if islands_make_sounds(map) { data::try_json(&crate::assets_dir().join("data/island_sounds.json")).unwrap_or_default() } else { serde_json::Value::Null };
    let mesh_effects = data::try_json(&crate::assets_dir().join("data/mesh_effects.json")).unwrap_or_default();
    for (i, o) in map["objects"].as_array().into_iter().flatten().enumerate() {
        let ty = o["type"].as_str().unwrap_or_default();
        let glb = format!("{}.glb", o["scene"].as_str().unwrap_or_default());
        let tf = scenery_transform(o, game_rotation(&o["rot"]), &scenery);
        let e = commands.spawn((Scenario, crate::data::scene(assets, &glb), tf, super::SceneryIndex(i as u32))).id();
        commands.entity(e).insert((crate::clips::SceneLoop(o["scene"].as_str().unwrap_or_default().into()), data::crew_nodes::SceneryType(ty.into())));
        if let Some(clip) = crate::environment::Clip::scenery(assets, &glb) {
            commands.entity(e).insert(clip);
        }
        if let Some(body) = shapes.obstacle(ty, &tf) {
            commands.entity(e).insert(body);
        }
        // Every base/island with dock points is dockable on every map type, not only campaign bases a rule sets up.
        if let Some(d) = crate::docking::dockable_for(&docks, ty) {
            commands.entity(e).insert(d);
        }
        if let Some(i) = island_sounds.get(ty) {
            commands.entity(e).insert(crate::audio::IslandLoop { sound: i["sound"].as_str().unwrap_or_default().into(), max: i["distance"].as_f64().unwrap_or(200.0) as f32 });
        }
        for p in mesh_effects[o["scene"].as_str().unwrap_or_default()].as_array().into_iter().flatten() {
            let name = |k: &str| p[k].as_str().unwrap_or_default();
            if let Some(effect) = ambient_effect(name("kind"), name("effect")) {
                let local = Transform::from_translation(game_to_bevy(&p["pos"]));
                fx::spawn(commands, fxl, effect, Some(e), local, tf * local, false);
            }
        }
        if ty.starts_with("Terrain_BlackHole") {
            // The funnel mesh is not drawn: the reference video shows only the effect's glow, beam and ribbons.
            commands.entity(e).insert(Visibility::Hidden);
            blackhole::spawn(commands, fxl, ty, game_to_bevy(&o["pos"]));
        }
        if let Some(mut rock) = combat::Asteroid::new(ty, o["group"].as_str().unwrap_or(""), asteroids) {
            rock.id = o["id"].as_i64().unwrap_or(-1);
            commands.entity(e).insert(rock);
        }
        if o["id"].is_i64() {
            bases.push((e, o.clone()));
        }
    }
    bases
}

/// The effect file of one ambient point of a mesh scene (`data/mesh_effects.json`): the effect its world object names for the
/// point (`effect`), or the volcano smoke for `VolcanoSmoke` points.
pub(super) fn ambient_effect<'a>(kind: &str, effect: &'a str) -> Option<&'a str> {
    if kind == "VolcanoSmoke" {
        return Some("VolcanoSmoke");
    }
    Some(effect).filter(|e| !e.is_empty())
}

/// Skirmish on a retail map (assets/maps/<id>.json from World/*.twt): scenery, skybox and music from the map; our fleet at
/// the first player's start point, the enemy fleet at the first player of another team, both in formation facing their
/// start vectors. Without a map: the test arena (player at the origin, enemies on a ring).
pub fn spawn_scenario(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &fx::FxLib, shapes: &collision::Shapes, asteroids: &data::AsteroidDefs, cfg: &Config) {
    info!("battle start: map={:?} player={} allies={:?} enemies={:?}", cfg.map, cfg.player, cfg.allies, cfg.enemies);
    commands.queue(super::reset_sim);
    commands.queue(resume_scenario);
    commands.insert_resource(crate::loading::Loading::default());
    commands.remove_resource::<crate::rules::skirmish::SkirmishScript>();
    let map = cfg.map.as_deref().and_then(data::map_json);
    commands.insert_resource(MapLighting(map.as_ref().and_then(lighting_of)));
    let sky = map.as_ref().and_then(|m| m["sky"].as_str()).map_or_else(|| "skybox_07".into(), |s| s.rsplit_once("_Layer").map_or(s, |x| x.0).to_string());
    let mut sky_entity = commands.spawn((Scenario, Sky, Transform::from_scale(Vec3::splat(8000.0)), Visibility::default()));
    match view::hd_sky_file(assets_dir(), &sky) {
        Some(file) => sky_entity.insert(view::HdSky(assets.load(file))),
        // The retail sphere and the original's generated stars, a new pattern each battle; a baked sky has its own stars.
        None => sky_entity.insert(crate::data::scene(assets, &format!("{sky}.glb"))).with_child((
            Mesh3d(assets.add(view::star_mesh(&view::starfield(crate::clock_seed() as u32)))),
            MeshMaterial3d(assets.add(StandardMaterial { unlit: true, ..default() })),
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        )),
    };
    let track = map.as_ref().and_then(|m| m["music"].as_str()).unwrap_or("BTL_NavyBig_Full02");
    let mission = campaign::is_mission(cfg.map.as_deref());
    let campaign = map.as_ref().is_some_and(|m| data::MapDoc::from_value(m).is_campaign(mission));
    commands.insert_resource(super::Battle { campaign });
    if !mission {
        // the mission's rules choose its music
        let m = audio::music(commands, assets, track);
        commands.entity(m).insert(Scenario);
    }
    let ours: Vec<String> = std::iter::once(cfg.player.clone()).chain(cfg.allies.iter().cloned()).collect();
    // Each battle starts with its own alliance table (the mission's or the lobby's replace this one) and its own players.
    commands.insert_resource(alliance::Alliances::default());
    commands.insert_resource(crate::commands::Players::default());
    if let Some(map) = &map {
        let bases = spawn_map_objects(commands, assets, fxl, shapes, asteroids, map);
        nebula::spawn(commands, assets, fxl, map);
        if mission {
            campaign::spawn(commands, assets, lib, fxl, cfg.map.as_deref().unwrap(), &bases, cfg.mission_ship.as_deref());
            // Not retail: a custom mission's map places mines like a skirmish map does. Retail missions never read their `mines` key.
            if campaign::is_custom(cfg.map.as_deref().unwrap()) {
                spawn_mines(commands, map);
            }
        } else if let Some(refusal) = skirmish_refusal(cfg.map.as_deref().unwrap_or_default(), map) {
            // Not a panic: as a mission that cannot load (`campaign::spawn`), the log says why and the game goes back to the main
            // menu (the lobby refuses such a map before this).
            error!("{refusal}; back to the main menu");
            commands.queue(|world: &mut World| world.resource_mut::<NextState<crate::menu::Screen>>().set(crate::menu::Screen::Main));
        } else {
            spawn_skirmish(commands, assets, lib, fxl, cfg, map, &bases, &ours);
        }
    } else {
        spawn_arena(commands, assets, lib, fxl, cfg, &ours);
    }
    commands.insert_resource(crate::combat::ArmedBank::default());
    start_undecided(commands);
}

/// The alliance table a skirmish starts with (PROVISIONAL). Every map player has a side of its own (a player's side is the one owner its
/// ships and bases store, and its name is looked up from it, `Alliances::owner`): a played slot holds its group's side, one nobody plays
/// the next free side. At load each is allied only with itself (and with NO PLAYER, everyone's ally); the map's allied pairs
/// (`alliances`) are then allied, or on older imports without them a player nobody plays is allied with its team's or its fleet type's
/// group. At launch every pair of lobby groups in the battle is set from the lobby: allied when on one team, hostile otherwise. A map
/// script's own fleet (no lobby slot: Mousetrap's Procyon supply fleet, Convoy Raid's convoys) keeps the map's pairs (#710), or on
/// older imports its team's.
pub fn battle_alliances(groups: &[crate::Group], players: &[serde_json::Value], pairs: Option<&serde_json::Value>) -> alliance::Alliances {
    let mut table = alliance::Alliances::default();
    let mut next = groups.iter().map(|g| g.side.0 + 1).max().unwrap_or(0);
    let mut old_import_allies = vec![];
    for (i, p) in players.iter().enumerate() {
        let Some(name) = p["name"].as_str() else { continue };
        let team = p["team"].as_i64().unwrap_or(-1) as i32;
        let side = match groups.iter().find(|g| g.player == i) {
            Some(g) => g.side,
            None => {
                next += 1;
                Side(next - 1)
            }
        };
        table.add_player(name, side);
        if pairs.is_none() {
            // Allied with every group of its team (it used to take one's side, so it had that side's allies), else with its fleet
            // type's group.
            let own = groups.iter().find(|g| g.player == i);
            let team = own.map_or(team, |g| g.team);
            let mates: Vec<Side> = match own {
                None => groups.iter().filter(|g| team >= 0 && g.team == team).map(|g| g.side).collect(),
                Some(g) if g.slot.is_none() => groups.iter().filter(|o| o.slot.is_some() && team >= 0 && o.team == team).map(|o| o.side).collect(),
                Some(_) => vec![],
            };
            let mates =
                if mates.is_empty() && own.is_none() { faction(name).and_then(|f| groups.iter().find(|g| g.race == f)).map(|g| g.side).into_iter().collect() } else { mates };
            old_import_allies.extend(mates.into_iter().map(|m| (side, m)));
        }
    }
    for (a, b) in old_import_allies {
        table.set(a, b, true);
    }
    for pair in pairs.and_then(|p| p.as_array()).into_iter().flatten() {
        if let (Some(a), Some(b)) = (pair[0].as_str().and_then(|a| table.side_of(a)), pair[1].as_str().and_then(|b| table.side_of(b))) {
            table.set(a, b, true);
        }
    }
    for (a, b) in groups.iter().flat_map(|a| groups.iter().map(move |b| (a, b))).filter(|(a, b)| a.side != b.side && a.slot.is_some() && b.slot.is_some()) {
        table.set(a.side, b.side, a.team >= 0 && a.team == b.team);
    }
    table
}

/// Why skirmish map `id` cannot start a battle, or none: a map with no `players` has no start point for any fleet.
pub(super) fn skirmish_refusal(id: &str, map: &serde_json::Value) -> Option<String> {
    map["players"]
        .as_array()
        .is_none_or(Vec::is_empty)
        .then(|| format!("map {id:?} has no players: no fleet can be placed, the battle does not start (maps/{id}/map.json `players`)"))
}

/// A skirmish map's battle: the fleets of its players at their start points, the victory rules, the map script, mines, animals and bases.
#[expect(clippy::too_many_arguments, reason = "a step of the battle spawn system: takes the system's queries and resources")]
fn spawn_skirmish(
    commands: &mut Commands,
    assets: &AssetServer,
    lib: &Library,
    fxl: &fx::FxLib,
    cfg: &Config,
    map: &serde_json::Value,
    bases: &[(Entity, serde_json::Value)],
    ours: &[String],
) {
    commands.remove_resource::<campaign::Mission>();
    let players = map["players"].as_array().cloned().unwrap_or_default();
    let mut groups = if cfg.groups.is_empty() {
        // Command line: our fleet at the first player, the enemy fleet at the first player of another team.
        let us = &players[0];
        let them = players.iter().position(|p| p["team"] != us["team"]).unwrap_or(players.len().min(2) - 1);
        let fleet = |f: &[String]| f.iter().map(|n| (n.clone(), None, None)).collect();
        vec![
            Group {
                player: 0,
                slot: Some(0),
                side: Side::Player,
                human: true,
                race: Race::from_twt(players[0]["race"].as_u64().unwrap_or(4)),
                team: players[0]["team"].as_i64().unwrap_or(-1) as i32,
                ships: fleet(ours),
                ..default()
            },
            Group {
                player: them,
                slot: Some(1),
                side: Side::Enemy,
                race: Race::from_twt(players[them]["race"].as_u64().unwrap_or(4)),
                team: players[them]["team"].as_i64().unwrap_or(-1) as i32,
                ships: fleet(&cfg.enemies),
                ..default()
            },
        ]
    } else {
        cfg.groups.clone()
    };
    if cfg.script == Some(crate::smoke::Script::Fleet)
        && let Some(player) = (0..players.len()).find(|i| !groups.iter().any(|g| g.player == *i))
    {
        // An allied computer fleet of its own (allied with the human below).
        let side = Side(groups.iter().map(|g| g.side.0).max().unwrap_or(0) + 1);
        groups.push(Group { player, side, team: -1, ships: vec![(ship::DEFAULT_SHIP.into(), None, Some("Allied captain".into()))], ..default() });
    }
    // A map with its own script (Convoy Raid's convoys, ...): the ships of its non-playable players join the battle on their
    // team's side, and every ship carries its map player and rule name for the script (rules::skirmish).
    let map_id = cfg.map.clone().unwrap_or_default();
    // The map's script, read once for the ship names, setups, end rules, rule script and animals below.
    let script_json = data::try_json(&crate::assets_dir().join(format!("maps/{map_id}/script.json")));
    let script_names = script_json.as_ref().and_then(crate::rules::skirmish::ship_names);
    let setups = script_json.as_ref().map(super::setup::Setups::read).unwrap_or_default();
    if script_names.is_some() {
        for (p, pl) in players.iter().enumerate() {
            if pl["playable"] == true || groups.iter().any(|g| g.player == p) {
                continue;
            }
            let placed: Vec<&serde_json::Value> = map["ships"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|o| o["player"].as_u64() == Some(p as u64) && o["type"].as_str().is_some_and(|t| lib.classes.iter().any(|c| c.name == t)))
                .collect();
            if placed.is_empty() {
                continue;
            }
            let team = pl["team"].as_i64().unwrap_or(-1) as i32;
            // A player of its own (`battle_alliances` allies it by the map's pairs, or on older imports with its team).
            let side = Side(groups.iter().map(|g| g.side.0).max().unwrap_or(0) + 1);
            groups.push(Group {
                player: p,
                side,
                team,
                ids: placed.iter().map(|o| o["id"].as_i64()).collect(),
                ships: placed
                    .iter()
                    .map(|o| {
                        (o["type"].as_str().unwrap_or_default().into(), Some([0, 1, 2].map(|i| o["pos"][i].as_f64().unwrap_or(0.0) as f32)), o["name"].as_str().map(String::from))
                    })
                    .collect(),
                ..default()
            });
        }
    }
    let mut namer = Namer::new();
    let mut roster = alliance::Roster { changeable: map["alliance_change"].as_bool().unwrap_or(false), ..default() };
    let mut alliances = battle_alliances(&groups, &players, map.get("alliances"));
    if cfg.script == Some(crate::smoke::Script::Fleet)
        && let Some(ally) = groups.iter().find(|g| g.slot.is_none() && g.ships.iter().any(|s| s.2.as_deref() == Some("Allied captain")))
    {
        alliances.set(ally.side, Side::Player, true);
    }
    // The human this machine plays: `--as-player`'s row when it is a human's, else the first human (#369 decision 4).
    let humans: Vec<Option<u8>> = groups.iter().filter(|g| g.human).map(|g| g.slot).collect();
    let mine = crate::commands::as_player().map(|p| Some(p.0)).filter(|s| humans.contains(s)).or_else(|| humans.first().copied());
    if let Some(p) = crate::commands::as_player().filter(|p| !humans.contains(&Some(p.0))) {
        warn!("--as-player {}: no human plays that row; this machine plays the first human", p.0);
    }
    // Before any ship spawns: a command ship's hook marks the view's ship by it (`commands::commander_set`).
    if let Some(local) = mine.flatten() {
        commands.queue(move |w: &mut World| w.resource_mut::<crate::commands::Players>().local = crate::commands::PlayerId(local));
    }
    for g in &groups {
        let Some(p) = players.get(g.player) else { continue };
        let f = game_to_bevy(&p["forward"]);
        let heading = crate::geom::heading_of(f);
        let radii: Vec<f32> = g.ships.iter().map(|(n, ..)| lib.classes[lib.index(n)].sphere.1).collect();
        let kind = ship::Formation::from_index(p["formation"].as_u64().unwrap_or(0) as usize);
        let slots: Vec<_> = ship::formation_slots(kind, &radii).into_iter().map(|v| game_to_bevy(&p["start"]) + Quat::from_rotation_y(heading) * v).collect();
        // The fleet's owner is its side; its rules name is the map player's (`battle_alliances`), or for a map player without a name
        // `player<N>`.
        let owner: crate::names::Owner = p["name"].as_str().map_or_else(|| format!("player{}", g.player), String::from).into();
        let computer = crate::menu::strings()["IDGS_TPFRONTENDTEXT01_COMPUTER"].as_str().unwrap_or("Computer");
        let shown = crate::stats::summary_name(g.row.as_ref().map(|(n, _)| n), g.player, p["name"].as_str(), computer);
        if let Some((name, flag)) = &g.row {
            let colour = p["color"]
                .as_array()
                .filter(|c| c.len() >= 3)
                .map_or(Color::WHITE, |c| Color::srgb(c[0].as_f64().unwrap_or(1.0) as f32, c[1].as_f64().unwrap_or(1.0) as f32, c[2].as_f64().unwrap_or(1.0) as f32));
            roster.rows.push(alliance::Row::new(name.clone(), *flag, colour, g.side));
        }
        alliances.add_player(&owner, g.side);
        let player = g.slot.map(crate::commands::PlayerId);
        if g.human || player.is_some() {
            let (side, human, local) = (g.side, g.human, g.human && g.slot == mine.flatten());
            commands.queue(move |w: &mut World| {
                let mut players = w.resource_mut::<crate::commands::Players>();
                let id = player.unwrap_or_default();
                players.list.insert(id, crate::commands::Player { side, human });
                if local {
                    players.local = id;
                    w.resource_mut::<ship::Fleets>().local = side;
                }
            });
        }
        for (i, ((name, at, label), slot)) in g.ships.iter().zip(slots).enumerate() {
            let pos = at.map_or(slot, |a| game_to_bevy(&serde_json::json!(a)));
            let label = label.clone().or_else(|| namer.pick(lib, name));
            let e = spawn_ship(commands, assets, lib, fxl, name, g.side, pos, heading, label.clone());
            let id = g.ids.get(i).copied().flatten();
            commands.entity(e).insert((ship::FleetMember(i), MapObject { id, start: g.side }));
            if let Some(n) = &shown {
                commands.entity(e).insert(crate::stats::SummaryName(n.clone()));
            }
            if let Some(c) = p["color"].as_array().filter(|c| c.len() >= 3) {
                let k = |i: usize| c[i].as_f64().unwrap_or(0.0) as f32;
                commands.entity(e).insert(PlayerColor(Color::srgb(k(0), k(1), k(2))));
            }
            // The unit name the rules and the console see: the map script's name for the ship (none for a lobby ship), and on a map
            // without a script the name on its banner.
            let unit_name = match &script_names {
                Some(names) => id.and_then(|id| names.get(&id).cloned()).unwrap_or_default(),
                None => label.unwrap_or_else(|| name.clone()),
            };
            commands.entity(e).insert(campaign::MissionShip::placed(id.unwrap_or(-1), unit_name));
            // A computer fleet built in the lobby carries its crew (`SkirmishCrew` below); its ships left without crew have empty posts
            // like ours (retail saves: factor 1.125, scan x1.125). A ship the map placed takes its Setup Ship, as in a mission: its
            // Boardable flag always, its crew skill when a computer plays it (a human's crew comes from its posts). Only placed ships
            // have ids, so a lobby-built fleet has no Setup Ship. A computer's pre-placed ship without one keeps the measured crewed factor.
            let built = g.crew.iter().any(|c| c.iter().any(|r| !r.is_empty()));
            let setup = id.and_then(|id| setups.ship(id));
            if let Some(setup) = setup {
                setup.apply(commands, e, name, !g.human);
            } else if !g.human && !built {
                uncrewed(commands, e, name, false);
            }
            if let Some(fit) = g.weapons.get(i).filter(|fit| !fit.is_empty()) {
                commands.entity(e).insert(crate::crew_arms::WeaponFit(fit.clone()));
            }
            if let Some(crew) = g.crew.get(i).filter(|c| c.iter().any(|r| !r.is_empty())) {
                commands.entity(e).insert(crate::crew_arms::SkirmishCrew(crew.clone()));
            } else if g.human || built {
                uncrewed(commands, e, name, true);
            }
            if g.human && i == 0 {
                commands.entity(e).insert(crate::commands::Commander(player.unwrap_or_default()));
            }
        }
        let owner = g.side;
        // The fleet gets its map slot's formation type and its ships stand in their spots, but no ship holds formation: the original
        // starts with hold off (docs/re/fleet-controls.md), so every ship picks its own target from the first think.
        commands.queue(move |w: &mut World| ship::set_formation(w, owner, Some(kind), false));
    }
    if roster.rows.is_empty() {
        commands.remove_resource::<alliance::Roster>();
    } else {
        commands.insert_resource(roster);
    }
    // The map's own end rules, when we model all of them (else the plain "no enemy ships left" outcome stays).
    let map_teams = map["teams"].as_array().cloned().unwrap_or_default();
    let teams: Vec<(String, Vec<Side>)> = if map_teams.is_empty() {
        // Without map teams: one per lobby team (a slot on no team is its own).
        let mut teams: Vec<(String, Vec<Side>)> = vec![];
        for g in &groups {
            let name = if g.team >= 0 { format!("team{}", g.team) } else { format!("side{}", g.side.0) };
            match teams.iter_mut().find(|t| t.0 == name) {
                Some(t) if !t.1.contains(&g.side) => t.1.push(g.side),
                Some(_) => {}
                None => teams.push((name, vec![g.side])),
            }
        }
        teams
    } else {
        map_teams
            .iter()
            .enumerate()
            .map(|(i, t)| (t["name_id"].as_str().unwrap_or_default().to_string(), groups.iter().filter(|g| g.team == i as i32).map(|g| g.side).collect()))
            .collect()
    };
    // A condition of the map's end rules may name a group of its script instead of listing object ids. A map that lets its script
    // decide (`"victory": "script"`) needs the victory rules even without usable map rules of its own.
    let script_groups = script_json.as_ref().map_or(serde_json::Value::Null, |s| s["groups"].clone());
    let scripted = script_json.as_ref().is_some_and(crate::rules::skirmish::script_decides);
    match victory::Victory::from_map_in(map, teams.clone(), &script_groups) {
        Some(v) => commands.insert_resource(v),
        None if scripted => commands.insert_resource(victory::Victory::scripted(teams)),
        None => commands.remove_resource::<victory::Victory>(),
    }
    let rosters = map_teams
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let names = players.iter().filter(|p| p["team"].as_i64() == Some(i as i64)).filter_map(|p| p["name"].as_str().map(String::from)).collect();
            (t["name_id"].as_str().unwrap_or_default().to_string(), names)
        })
        .collect();
    match script_json.as_ref().map(|data| crate::rules::skirmish::SkirmishScript::load(&map_id, data, rosters)) {
        Some(s) => commands.insert_resource(s),
        None => {
            if campaign::start_requested() {
                warn!("--fire-rule / --start-at: map '{map_id}' has no script.json, so there are no rules to fire and nothing runs them; they are ignored");
            }
            commands.remove_resource::<crate::rules::skirmish::SkirmishScript>();
        }
    }
    // Mines the map placed (Border Dispute, Red Rover): the script gives each field to a player.
    spawn_mines(commands, map);
    // The map's space whales and dragons (named in its script's environment).
    if let Some(script) = &script_json {
        crate::environment::spawn(commands, assets, script, true);
    }
    spawn_bases(commands, assets, lib, bases, &players, &setups, &alliances);
    commands.insert_resource(alliances);
}

/// The mines a map places (`mines`: `[{type, id, pos}]`), resting where the map put them until a script hands them to a player.
fn spawn_mines(commands: &mut Commands, map: &serde_json::Value) {
    for m in map["mines"].as_array().into_iter().flatten() {
        let (Some(bullet), Some(id)) = (m["type"].as_str(), m["id"].as_i64()) else { continue };
        commands.spawn((Scenario, combat::MapMine { id, bullet: bullet.into(), owner: String::new(), side: None }, Transform::from_translation(game_to_bevy(&m["pos"]))));
    }
}

/// What a scenery type (a map object's `type`) is: for a type with a ship class, that class's [`ClassKind`] (its `ship.json` key
/// `kind`, spelled in lower case: `"base"`, `"island"`, `"asteroid"`, `"wreck"`, `"other"`); otherwise, and for a class that says
/// nothing, read from its name ([`scenery_kind`]). PROVISIONAL: the retail naming (`Base_...`, `Island...`, `Asteroid...`,
/// `..._Wrecked`); the retail types carry no kind of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SceneryKind {
    /// `Base_...`: a tower or camp; with a ship class that has guns it fires for its owner and can be boarded.
    Base,
    /// `Island...`: an `Island_...` type with an armed class (the volcanoes) fires on everyone and belongs to nobody.
    Island,
    /// `Asteroid...`: an `Asteroid_..._Armed` one with an armed class is owned like a base.
    Asteroid,
    /// A wrecked hull (`..._Wrecked`, `rules::refs::is_wrecked_hull`).
    Wreck,
    Other,
}

/// The kind of scenery type `ty` (see [`SceneryKind`]); a wreck first, then by prefix.
pub fn scenery_kind(ty: &str) -> SceneryKind {
    if crate::rules::refs::is_wrecked_hull(ty) {
        SceneryKind::Wreck
    } else if ty.starts_with("Base_") {
        SceneryKind::Base
    } else if ty.starts_with("Island") {
        SceneryKind::Island
    } else if ty.starts_with("Asteroid") {
        SceneryKind::Asteroid
    } else {
        SceneryKind::Other
    }
}

/// Whether a map object of type `ty` gets an owner from its `player` (an index into the map's `players`, or a mission's): a base, or
/// an armed asteroid (`Asteroid_..._Armed`). Any other object ignores `player`. PROVISIONAL, as [`SceneryKind`].
pub fn takes_owner(ty: &str) -> bool {
    ty.starts_with("Base_") || (ty.starts_with("Asteroid_") && ty.ends_with("_Armed"))
}

/// Whether a map object of type `ty` is armed when a ship class of that name with guns exists: what [`takes_owner`] takes, and the
/// `Island_...` types (armed islands, nobody's).
pub fn may_be_armed(ty: &str) -> bool {
    takes_owner(ty) || ty.starts_with("Island_")
}

/// What a ship class is as map scenery (#927): its [`SceneryKind`], whether a map object of it gets an owner from its `player`, and
/// whether one is armed when the class has guns (`spawn_bases`). Each of the three is decided on its own, in this order:
///
/// 1. the class's own optional `ship.json` key (`kind`, `takes_owner`, `armed`; Not retail: an optional addition to format 1);
/// 2. for a class that `extends` another, that class's resolved value: the mod overlay writes it into the merged `ship.json`
///    ([`ClassKind::fill`]), so `{"extends": "Asteroid_Large_Armed"}` under any name is an owned, armed asteroid;
/// 3. the name rule ([`scenery_kind`], [`takes_owner`], [`may_be_armed`]; PROVISIONAL), the only rule for a type with no class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClassKind {
    pub kind: SceneryKind,
    pub takes_owner: bool,
    pub armed: bool,
}

impl ClassKind {
    /// The `ship.json` keys that say it, in the order of the fields.
    pub const KEYS: [&'static str; 3] = ["kind", "takes_owner", "armed"];

    /// Step 3: what the name `ty` says.
    pub fn by_name(ty: &str) -> Self {
        Self { kind: scenery_kind(ty), takes_owner: takes_owner(ty), armed: may_be_armed(ty) }
    }

    /// Each key of `ship.json` the class gives, over the same value of `fallback`. A value of the wrong type counts as absent (the loader
    /// refuses such a ship).
    pub fn over(ship: &serde_json::Value, fallback: Self) -> Self {
        Self::keys_over(serde_json::from_value(ship["kind"].clone()).ok(), ship["takes_owner"].as_bool(), ship["armed"].as_bool(), fallback)
    }

    /// The three keys, as the loader has them read, each over the same value of `fallback`.
    pub(crate) fn keys_over(kind: Option<SceneryKind>, takes_owner: Option<bool>, armed: Option<bool>, fallback: Self) -> Self {
        Self { kind: kind.unwrap_or(fallback.kind), takes_owner: takes_owner.unwrap_or(fallback.takes_owner), armed: armed.unwrap_or(fallback.armed) }
    }

    /// The type `ty` of the asset folder `root` (an overlay, or the imported assets): its class's (`ships/<ty>/ship.json`, which in an
    /// overlay carries what it inherits) where it has one that reads, else the name rule.
    pub fn in_root(root: &std::path::Path, ty: &str) -> Self {
        let ship = crate::modding::is_name(ty).then(|| crate::data::try_json(&root.join("ships").join(ty).join("ship.json"))).flatten();
        ship.map_or_else(|| Self::by_name(ty), |s| Self::of(ty, &s))
    }

    /// The class `ty` whose merged `ship.json` (as the overlay leaves it: an extending class carries its parent's values) is `ship`.
    /// What the loader decides.
    pub fn of(ty: &str, ship: &serde_json::Value) -> Self {
        Self::over(ship, Self::by_name(ty))
    }

    /// Writes this value into `ship` (an object), the `ship.json` of class `ty`, for each key it does not have (or has as `null`) and whose value is not
    /// what the name `ty` gives anyway: what the overlay does to the merged `ship.json` of a class that extends a class of this kind
    /// (step 2). So a class whose parent says what its own name says gets no key, and its file stays as before.
    pub fn fill(self, ty: &str, ship: &mut serde_json::Value) {
        let Some(o) = ship.as_object_mut() else { return };
        let json = |k: Self| [serde_json::to_value(k.kind).unwrap_or_default(), k.takes_owner.into(), k.armed.into()];
        for ((key, value), named) in Self::KEYS.into_iter().zip(json(self)).zip(json(Self::by_name(ty))) {
            // A `null` key is no key, as the loader reads it.
            if value != named && o.get(key).is_none_or(serde_json::Value::is_null) {
                o.insert(key.into(), value);
            }
        }
    }
}

/// Armed bases and islands of a skirmish map, with guns, damage and boarding state. A tower or camp belongs to the map object's
/// player when its class takes an owner (`ClassKind::takes_owner`), unless the map script's Setup Island names another, and fights for that owner's side in the alliance table; a capture
/// or a rule's owner change moves it. One of NO PLAYER never fires. Its Setup Island's gunnery and stance aim and hold its guns, as in a
/// mission. Armed islands (the volcanoes) belong to nobody: they fire on every ship and cannot be boarded. The armed asteroids (Convoy
/// Raid's belong to the pirate base's player) are owned like a base. PROVISIONAL.
fn spawn_bases(
    commands: &mut Commands,
    assets: &AssetServer,
    lib: &Library,
    bases: &[(Entity, serde_json::Value)],
    players: &[serde_json::Value],
    setups: &super::setup::Setups,
    table: &alliance::Alliances,
) {
    for (e, o) in bases {
        let Some(class) = o["type"].as_str().and_then(|t| lib.classes.iter().position(|c| c.name == t)).filter(|&c| lib.classes[c].kind.armed) else {
            continue;
        };
        // PROVISIONAL: a gunless base (Convoy Raid's pirate stockade) stays scenery in skirmish, as before it had a class: whether the
        // original lets skirmish fleets shoot or board it is not observed. Missions use its vitalToMission section (mission 6).
        if lib.classes[class].mounts.is_empty() {
            continue;
        }
        let island = lib.classes[class].kind.kind == SceneryKind::Island;
        let id = o["id"].as_i64().unwrap_or(-1);
        let setup = setups.island(id);
        let owner = base_owner(o, players, setup.and_then(|s| s.owner.as_deref()), lib.classes[class].kind.takes_owner);
        let states = combat::spawn_guns(commands, assets, lib, *e, class);
        commands.entity(*e).insert((combat::ArmedBase { class }, combat::DamageFx::new(&lib.classes[class]), combat::Health::new(&lib.classes[class]), states));
        if island {
            // An island no setup rule touches shoots with perfect aim (docs/re/volcanoes.md); it is nobody's, its side fixed.
            commands.entity(*e).insert(campaign::MissionBase::new(id, HOSTILE_TO_ALL));
            commands.entity(*e).insert(combat::IslandGunnery { accuracy: 0.0, silent: false, neutral: false });
        } else {
            // A base fights for its owner's side, which follows the owner: a capture or a rule's owner change moves it.
            commands.entity(*e).insert(campaign::MissionBase::new(id, table.side_or_neutral(&owner)));
            if let Some(s) = setup {
                commands.entity(*e).insert(s.gunnery);
            }
            // Boardable from the start, as on every map, until a 'Set Group/Unit Boardable' rule says otherwise.
            commands.entity(*e).insert(boarding::Boardable::base(
                &lib.classes[class].name,
                setup.and_then(|s| s.strength).filter(|s| *s > 0).unwrap_or(SKIRMISH_BASE_STRENGTH),
                true,
            ));
        }
    }
}

/// The test arena (a battle without a map): the player at the origin, the enemies on a ring.
fn spawn_arena(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &fx::FxLib, cfg: &Config, ours: &[String]) {
    commands.queue(|w: &mut World| {
        w.resource_mut::<ship::Fleets>().local = Side::Player;
        crate::commands::Players::single(w);
        let mut table = alliance::Alliances::default();
        table.add_player("Player", Side::Player);
        table.add_player("Enemy", Side::Enemy);
        w.insert_resource(table);
    });
    let mut namer = Namer::new();
    for (i, name) in ours.iter().enumerate() {
        let label = namer.pick(lib, name);
        let e = spawn_ship(commands, assets, lib, fxl, name, Side::Player, Vec3::new(40.0 * i as f32, 0.0, 0.0), 0.0, label.clone());
        // Its unit name for the console: the banner's, as on a map without a script.
        commands.entity(e).insert((ship::FleetMember(i), campaign::MissionShip::placed(-1, label.unwrap_or_else(|| name.clone()))));
        if i == 0 {
            commands.entity(e).insert(crate::commands::Commander::default());
        }
    }
    for (i, name) in cfg.enemies.iter().enumerate() {
        let test = matches!(cfg.script, Some(crate::smoke::Script::FxTest | crate::smoke::Script::Target));
        let a = if test { 0.0 } else { 0.9 + i as f32 * 0.9 };
        let d = if test { 70.0 } else { 130.0 + 25.0 * i as f32 };
        let pos = Vec3::new(ops::cos(a) * d, 0.0, ops::sin(a) * d);
        let label = namer.pick(lib, name);
        let e = spawn_ship(commands, assets, lib, fxl, name, Side::Enemy, pos, ops::atan2(pos.x, pos.z), label.clone());
        commands.entity(e).insert(campaign::MissionShip::placed(-1, label.unwrap_or_else(|| name.clone())));
    }
}

/// The owner of a map's tower or camp: its Setup Island's 'Player/Owner' (`setup_owner`) when the map script names one, else the map
/// object's player when its class `takes_owner` (`ClassKind`; none, or a class that takes no owner: NO PLAYER). PROVISIONAL.
pub(super) fn base_owner(object: &serde_json::Value, players: &[serde_json::Value], setup_owner: Option<&str>, takes_owner: bool) -> String {
    let placed = || object["player"].as_u64().filter(|_| takes_owner).and_then(|i| players.get(i as usize)).and_then(|p| p["name"].as_str()).unwrap_or_default().to_string();
    setup_owner.map_or_else(placed, String::from)
}

/// The side of an armed island: no ship belongs to it, so it fires on all of them.
pub const HOSTILE_TO_ALL: Side = Side(u8::MAX);

/// Boarding strength of a skirmish base whose map script gives none (the retail strengths are the script's 'Combat Strength'). PROVISIONAL.
const SKIRMISH_BASE_STRENGTH: i32 = 50;

/// Where a map object sits: `pos - rotation * origin`, so meshes, gun mounts, dock points and collision move together. `origin` is
/// the model-frame point placed at `pos` (game axes): the object's own `scene_origin`, else its type's in `scenery`
/// (`data/scenery.json`, `load_scenery`: the scene's root node offset, docs/re/scenery-placement.md section 2), else the model's origin.
pub fn scenery_transform(object: &serde_json::Value, rotation: Quat, scenery: &serde_json::Value) -> Transform {
    let kind = object["type"].as_str().unwrap_or_default();
    let origin = object.get("scene_origin").or_else(|| scenery[kind].get("scene_origin")).map_or(Vec3::ZERO, game_to_bevy);
    Transform::from_translation(game_to_bevy(&object["pos"]) - rotation * origin).with_rotation(rotation)
}

/// Scene origins by world object type (`data/scenery.json`, `tools/export_scenery.py`); empty when the import has none.
pub fn load_scenery() -> serde_json::Value {
    load_scenery_in(crate::assets_dir())
}

/// `load_scenery` of the asset root `root`.
pub fn load_scenery_in(root: &std::path::Path) -> serde_json::Value {
    data::try_json(&root.join("data/scenery.json")).unwrap_or_default()
}

/// TWT stores native matrix columns without reordering; B = C M Cᵀ, C(x,y,z) = (x,z,-y).
pub fn game_rotation(r: &serde_json::Value) -> Quat {
    let m = |i: usize| r[i].as_f64().unwrap_or(if i.is_multiple_of(4) { 1.0 } else { 0.0 }) as f32;
    let game = Mat3::from_cols(Vec3::new(m(0), m(1), m(2)), Vec3::new(m(3), m(4), m(5)), Vec3::new(m(6), m(7), m(8)));
    let c = Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y);
    Quat::from_mat3(&(c * game * c.transpose())).normalize()
}

#[cfg(test)]
mod island_sound_tests {
    /// "Islands Make Sounds" is on unless the map turns it off (missions 7 and 8).
    #[test]
    fn islands_sound_unless_the_map_says_no() {
        assert!(super::islands_make_sounds(&serde_json::json!({})));
        assert!(super::islands_make_sounds(&serde_json::json!({"islands_make_sounds": true})));
        assert!(!super::islands_make_sounds(&serde_json::json!({"islands_make_sounds": false})));
    }
}
