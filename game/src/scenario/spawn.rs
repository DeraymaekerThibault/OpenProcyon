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
        // Every ship carries a crew and arms record (empty posts, stock guns until its source fills it; `crew_arms::apply`).
        crate::crew_arms::CrewArms::default(),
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

/// A battle: scenery and skybox from the map, then the battle on it (`spawn_map`), the same path for every map. Without a map: the test
/// arena (player at the origin, enemies on a ring).
pub fn spawn_scenario(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &fx::FxLib, shapes: &collision::Shapes, asteroids: &data::AsteroidDefs, cfg: &Config) {
    info!("battle start: map={:?} player={} allies={:?} enemies={:?}", cfg.map, cfg.player, cfg.allies, cfg.enemies);
    commands.queue(super::reset_sim);
    commands.queue(resume_scenario);
    commands.insert_resource(crate::loading::Loading::default());
    commands.remove_resource::<crate::rules::BattleScript>();
    commands.remove_resource::<campaign::CampaignRun>();
    let map = cfg.map.as_deref().and_then(data::map_json);
    commands.insert_resource(MapLighting(map.as_ref().and_then(lighting_of)));
    // The world box every ship's border zone defaults to (`border::Zone`), set before any ship is created.
    commands.insert_resource(crate::border::Playable(map.as_ref().map_or_else(default, |m| crate::border::WorldBox::of_map(&data::MapDoc::from_value(m)))));
    let sky = map_sky(map.as_ref());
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
    let mission = campaign::is_mission(cfg.map.as_deref());
    let campaign = map.as_ref().is_some_and(|m| data::MapDoc::from_value(m).is_campaign(mission));
    commands.insert_resource(super::Battle { campaign });
    // No music here: a map's own world-start rule plays its track ('Play Music Track', #939 step 7); a map without a script plays its
    // `map.json` track (`spawn_map`).
    let ours: Vec<String> = std::iter::once(cfg.player.clone()).chain(cfg.allies.iter().cloned()).collect();
    // Each battle starts with its own alliance table (the map's replaces this one) and its own players.
    commands.insert_resource(alliance::Alliances::default());
    commands.insert_resource(crate::commands::Players::default());
    match &map {
        Some(map) => spawn_map(commands, assets, lib, fxl, (shapes, asteroids), cfg, map, &ours),
        None => spawn_arena(commands, assets, lib, fxl, cfg, &ours),
    }
    commands.insert_resource(crate::combat::ArmedBank::default());
    start_undecided(commands);
}

/// Back to the main menu: a battle that cannot start (the log says why).
fn refuse(commands: &mut Commands, why: &str) {
    error!("{why}; the battle cannot start, back to the main menu");
    commands.queue(|world: &mut World| world.resource_mut::<NextState<crate::menu::Screen>>().set(crate::menu::Screen::Main));
}

/// A battle on a map, one path for every map, mission or skirmish (#939): the map's rule file (`rules::BattleScript::load`); the map's
/// objects; who plays which fleet (a mission's placed ships, `mission_fleet`, or the lobby's, `lobby_fleet`) and the alliance table;
/// the bases, with the map's Setup Islands (`spawn_bases`); the fleets, with the map's Setup Ships (`spawn_fleet_ship`); the map's
/// mines, space whales and dragons. The campaign run starts here when the map is a mission.
#[expect(clippy::too_many_arguments, reason = "a step of the battle spawn system: takes the system's queries and resources")]
fn spawn_map(
    commands: &mut Commands,
    assets: &AssetServer,
    lib: &Library,
    fxl: &fx::FxLib,
    (shapes, asteroids): (&collision::Shapes, &data::AsteroidDefs),
    cfg: &Config,
    map: &serde_json::Value,
    ours: &[String],
) {
    let map_id = cfg.map.clone().unwrap_or_default();
    let mut script = match crate::rules::BattleScript::load(&map_id) {
        Ok(s) => s,
        Err(why) => return refuse(commands, &why),
    };
    // A mission is a map launched from its `mission.json`; every other map is played from the lobby (or the command line).
    let mission = script.as_ref().is_some_and(|s| s.script.mission);
    if !mission && let Some(why) = skirmish_refusal(&map_id, map) {
        return refuse(commands, &why);
    }
    let objects = spawn_map_objects(commands, assets, fxl, shapes, asteroids, map);
    nebula::spawn(commands, assets, fxl, map);
    let setups = script.as_ref().map(|s| super::setup::Setups::read(&s.data)).unwrap_or_default();
    let players = map["players"].as_array().cloned().unwrap_or_default();
    // `--ship`: the class the human's own ship becomes in a mission. A lifeboat class would spawn the command ship as a lifeboat, outside
    // the fleet.
    let mission_ship = cfg.mission_ship.as_deref().filter(|c| {
        let boat = lib.classes.iter().any(|k| k.is_lifeboat && k.name == *c);
        if boat {
            error!("--ship {c}: a lifeboat cannot be the command ship; the mission's own ship is used");
        }
        !boat
    });
    let fleet = match script.as_mut().filter(|_| mission) {
        Some(s) => mission_fleet(commands, lib, s, mission_ship),
        None => lobby_fleet(commands, lib, cfg, map, script.as_mut(), ours),
    };
    // The map's objects first, then the fleets, as the original places them.
    spawn_bases(commands, assets, lib, &objects, &players, &setups, &fleet.alliances);
    for ship in fleet.ships {
        spawn_fleet_ship(commands, assets, lib, fxl, &setups, ship);
    }
    for (owner, kind) in fleet.formations {
        // The fleet gets its map slot's formation type and its ships stand in their spots, but no ship holds formation: the original
        // starts with hold off (docs/re/fleet-controls.md), so every ship picks its own target from the first think.
        commands.queue(move |w: &mut World| ship::set_formation(w, owner, Some(kind), false));
    }
    // Mines the map placed (Border Dispute, Red Rover): the script gives each field to a player. No retail mission places any.
    spawn_mines(commands, map);
    // #939 step 8: end rules live in the map's script only; a map.json `victory` list (mod format 1) is no longer read.
    if map["victory"].as_array().is_some_and(|v| !v.is_empty()) && !script.as_ref().is_some_and(|s| crate::rules::battle_script::has_end_rule(&s.data)) {
        warn!("map '{map_id}': map.json `victory` is no longer read and its script.json has no end rule, so no rule ends the battle; move the end rules into script.json");
    }
    commands.insert_resource(fleet.alliances);
    match script {
        Some(script) => {
            // The map's space whales and dragons (named in its script's environment). Placed objects start visible; missions 1 and 2
            // hide their whales with their own world-start rules.
            crate::environment::spawn(commands, assets, lib, &script.data);
            commands.insert_resource(script);
            // After the script: the run hands the script the counters the mission before it handed on.
            if mission {
                let doc = data::MapDoc::from_value(map);
                let title = Some(doc.name_or_empty()).filter(|n| !n.is_empty()).unwrap_or(&map_id);
                start_campaign_run(commands, &map_id, mission_ship, doc.is_campaign(true).then_some(title));
            }
        }
        None => {
            if crate::rules::battle_script::start_requested() {
                warn!("--fire-rule / --start-at: map '{map_id}' has no script.json, so there are no rules to fire and nothing runs them; they are ignored");
            }
            // A map with no script has no rule to play its music: its `map.json` `music` track plays (mod format 1).
            // PROVISIONAL: every retail map has a script; what the original plays without one is not known.
            if let Some(track) = map["music"].as_str() {
                let m = audio::music(commands, assets, track);
                commands.entity(m).insert(Scenario);
            }
        }
    }
}

/// One ship a fleet brings into the battle, whatever placed it (a mission's ship list, a historical map's placed fleet, the lobby).
struct FleetShip {
    class: String,
    side: Side,
    pos: Vec3,
    heading: f32,
    /// The name on its banner (`ShipName`), when it has one of its own.
    banner: Option<String>,
    /// Its world object id (-1: none, a lobby-built ship): what its Setup Ship names it by.
    id: i64,
    /// The unit name the rules and the console see.
    unit: String,
    /// Its place in its fleet (`ship::FleetMember`); none for a lifeboat, which is no fleet's.
    slot: Option<usize>,
    /// Its crew and arms record: the lobby's picks, or empty (a campaign ship of the human's fills it from the roster,
    /// `crew_arms::campaign_records`).
    record: crate::crew_arms::CrewArms,
    /// A computer plays it and its fleet brings no named crew: it takes its Setup Ship's generic crew (`ShipSetup::apply`).
    generic: bool,
    commander: Option<crate::commands::PlayerId>,
    /// A placed lifeboat (mission 4).
    lifeboat: bool,
    colour: Option<Color>,
    summary: Option<String>,
}

/// The fleet routine, one for every ship a map or the lobby brings: the ship, its world state, its Setup Ship (a ship no Setup Ship
/// names takes `ShipSetup::UNSET`: boardable, an Average crew) and its crew and arms record, which `crew_arms::apply` then applies.
fn spawn_fleet_ship(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &fx::FxLib, setups: &super::setup::Setups, s: FleetShip) -> Entity {
    let e = spawn_ship(commands, assets, lib, fxl, &s.class, s.side, s.pos, s.heading, s.banner);
    commands.entity(e).insert(campaign::MissionShip::placed(s.id, s.unit));
    let setup = setups.ship(s.id).filter(|_| s.id >= 0).unwrap_or(super::setup::ShipSetup::UNSET);
    let record = setup.apply(commands, e, &s.class, s.record, s.generic);
    commands.entity(e).insert(record);
    if let Some(i) = s.slot {
        commands.entity(e).insert(ship::FleetMember(i));
    }
    if let Some(p) = s.commander {
        commands.entity(e).insert(crate::commands::Commander(p));
    }
    if s.lifeboat {
        commands.entity(e).insert(crate::lifeboats::Lifeboat);
    }
    if let Some(c) = s.colour {
        commands.entity(e).insert(PlayerColor(c));
    }
    if let Some(n) = s.summary {
        commands.entity(e).insert(crate::stats::SummaryName(n));
    }
    e
}

/// Who plays which ships on a map, and the alliance table they start with: what `spawn_map` spawns.
struct Fleet {
    ships: Vec<FleetShip>,
    alliances: alliance::Alliances,
    /// Each lobby fleet's formation type (its map slot's).
    formations: Vec<(Side, ship::Formation)>,
}

/// A mission's fleets: every ship of its rule file (`ships`) for the player that owns it (`group`), the human's own ship
/// (`campaign::human_ship`, `--ship` replacing its class) its command ship; the mission's alliance table. One human, player 0.
fn mission_fleet(commands: &mut Commands, lib: &Library, mission: &mut crate::rules::BattleScript, ship: Option<&str>) -> Fleet {
    let id = mission.map.clone();
    let mut ships: Vec<serde_json::Value> = mission.data["ships"].as_array().cloned().unwrap_or_else(|| {
        eprintln!("error: maps/{id}/mission.json has no \"ships\" list; no ships are placed");
        vec![]
    });
    // Wrecks and other hulls without a ship class are not simulated yet (docs/re/campaign.md); a ship without an id is skipped.
    ships.retain(|s| {
        if !lib.classes.iter().any(|c| Some(c.name.as_str()) == s["type"].as_str()) {
            return false;
        }
        let has_id = s["id"].as_i64().is_some();
        if !has_id {
            eprintln!("error: maps/{id}/mission.json: a ship of type {} has no integer `id`; skipped", s["type"]);
        }
        has_id
    });
    let primary_id = campaign::human_ship(&mut ships, &mission.data["player_start"], ship);
    commands.queue(move |w: &mut World| {
        w.resource_mut::<ship::Fleets>().local = Side::Player;
        crate::commands::Players::single(w);
    });
    // The battle's alliance table starts as the mission's (its allied player pairs); the rule update lends it back to the script.
    let alliances = std::mem::take(&mut mission.script.alliances);
    let ships = ships
        .iter()
        .enumerate()
        .map(|(slot, s)| {
            let id = s["id"].as_i64().unwrap_or(-1);
            let class = s["type"].as_str().unwrap_or_default().to_string();
            let group = s["group"].as_str().unwrap_or_default();
            // Each ship fights for its owner's side in the alliance table, a pre-placed lifeboat too (mission 4, a real one, found by
            // the class flag), outside any fleet roster.
            let boat = lib.classes.iter().any(|c| c.is_lifeboat && c.name == class);
            let side = alliances.side_or_neutral(group);
            // Jim spawns at his placed position and drives the retail 'Jim Arriving @ Start of Mission' path (rule 1).
            let forward = game_rotation(&s["rot"]) * Vec3::NEG_Z;
            FleetShip {
                side,
                pos: game_to_bevy(&s["pos"]),
                heading: crate::geom::heading_of(forward),
                banner: None,
                id,
                unit: s["name"].as_str().unwrap_or_default().into(),
                slot: (!boat).then_some(slot),
                // The human's ships take their record from the campaign roster (`crew_arms::campaign_records`); a computer's, the
                // generic crew of its Setup Ship.
                record: default(),
                generic: boat || side != Side::Player,
                commander: (id == primary_id && side == Side::Player).then(crate::commands::PlayerId::default),
                lifeboat: boat,
                colour: None,
                summary: None,
                class,
            }
        })
        .collect();
    Fleet { ships, alliances, formations: vec![] }
}

/// The campaign run of mission `id` (`--ship`: `ship`); its human is player 0 (`mission_fleet`). On a campaign map (`title`: the
/// mission's title) the launch writes the mission-start save (`campaign::start_save`), never in a network match (a mission is not
/// offered there) nor in a replay, and only in the game (a world without the campaign counters, such as a test's, writes none). Not retail: the run
/// hands the script the campaign counters the mission before it in the mod's campaign handed on.
fn start_campaign_run(commands: &mut Commands, id: &str, ship: Option<&str>, title: Option<&str>) {
    commands.insert_resource(campaign::CampaignRun { mission: id.into(), ship: ship.map(String::from) });
    let (id, title) = (id.to_string(), title.map(String::from));
    commands.queue(move |w: &mut World| {
        let values = w.get_resource::<campaign::CampaignValues>().map(|c| c.incoming(&id)).unwrap_or_default();
        if let Some(mut m) = w.get_resource_mut::<crate::rules::BattleScript>() {
            m.script.set_campaign_values(values);
        }
        // Not in a network match nor a replay, which play someone's battle, not a launch of the player's campaign.
        let played = [
            w.contains_resource::<crate::commands::lockstep::Turns>(),
            w.contains_resource::<crate::commands::net::lobby::NetLobby>(),
            w.contains_resource::<crate::commands::Replay>(),
        ];
        let points = w.get_resource::<campaign::CampaignPoints>().filter(|_| !played.contains(&true));
        if let Some(save) = title.zip(points).and_then(|(title, points)| campaign::start_save(&campaign::list_saves(), points, &title, &id)) {
            match campaign::write_save(&save) {
                Ok(()) => info!("mission-start save '{}' written", save.name),
                Err(e) => warn!("could not write the mission-start save '{}': {e}", save.name),
            }
        }
    });
}

/// A map played from the lobby (or the command line): the fleets of its players at their start points (a historical map's placed
/// fleets at their own places), and on a map with a script the ships of its non-playable players; the players, the in-battle roster
/// and the alliance table; the map's teams with the lobby's team of each played slot.
fn lobby_fleet(commands: &mut Commands, lib: &Library, cfg: &Config, map: &serde_json::Value, script: Option<&mut crate::rules::BattleScript>, ours: &[String]) -> Fleet {
    let players = map["players"].as_array().cloned().unwrap_or_default();
    let mut groups = if !cfg.groups.is_empty() {
        cfg.groups.clone()
    } else if let Some(placed) = crate::menu::placed_fleets(&data::MapDoc::from_value(map), lib) {
        // Command line on a historical map: the map's own placed fleets, as the lobby launches them (the first playable player is
        // the human). The command-line fleets would leave out the fleets its end rules name.
        info!("--map {:?}: a historical map plays its placed fleets; the command-line fleets are not used", cfg.map.as_deref().unwrap_or_default());
        placed
    } else {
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
    };
    if cfg.script == Some(crate::smoke::Script::Fleet)
        && let Some(player) = (0..players.len()).find(|i| !groups.iter().any(|g| g.player == *i))
    {
        // An allied computer fleet of its own (allied with the human below).
        let side = Side(groups.iter().map(|g| g.side.0).max().unwrap_or(0) + 1);
        groups.push(Group { player, side, team: -1, ships: vec![(ship::DEFAULT_SHIP.into(), None, Some("Allied captain".into()))], ..default() });
    }
    // A map with its own script (Convoy Raid's convoys, ...): the ships of its non-playable players join the battle on their
    // team's side, and every ship carries its map player and rule name for the script.
    let script_names = script.as_ref().and_then(|s| crate::rules::battle_script::ship_names(&s.data));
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
    let mut fleet = Fleet { ships: vec![], alliances: alliance::Alliances::default(), formations: vec![] };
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
        let colour = p["color"].as_array().filter(|c| c.len() >= 3).map(|c| {
            let k = |i: usize| c[i].as_f64().unwrap_or(0.0) as f32;
            Color::srgb(k(0), k(1), k(2))
        });
        if let Some((name, flag)) = &g.row {
            roster.rows.push(alliance::Row::new(name.clone(), *flag, colour.unwrap_or(Color::WHITE), g.side));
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
        // A ship the map placed has an id, so only it can have a Setup Ship; a lobby-built fleet keeps its lobby crew. A computer's
        // fleet that brings no named crew takes the generic crew of each ship's Setup Ship (Average without one).
        let built = g.crew.iter().any(|c| c.iter().any(|r| !r.is_empty()));
        for (i, ((name, at, label), slot)) in g.ships.iter().zip(slots).enumerate() {
            let label = label.clone().or_else(|| namer.pick(lib, name));
            let id = g.ids.get(i).copied().flatten();
            // The unit name the rules and the console see: the map script's name for the ship (none for a lobby ship), and on a map
            // without a script the name on its banner.
            let unit = match &script_names {
                Some(names) => id.and_then(|id| names.get(&id).cloned()).unwrap_or_default(),
                None => label.clone().unwrap_or_else(|| name.clone()),
            };
            fleet.ships.push(FleetShip {
                class: name.clone(),
                side: g.side,
                pos: at.map_or(slot, |a| game_to_bevy(&serde_json::json!(a))),
                heading,
                banner: label,
                id: id.unwrap_or(-1),
                unit,
                slot: Some(i),
                record: crate::crew_arms::CrewArms { crew: g.crew.get(i).cloned().unwrap_or_default(), banks: g.weapons.get(i).cloned().unwrap_or_default(), generic: None },
                generic: !g.human && !built,
                commander: (g.human && i == 0).then(|| player.unwrap_or_default()),
                lifeboat: false,
                colour,
                summary: shown.clone(),
            });
        }
        fleet.formations.push((g.side, kind));
    }
    if roster.rows.is_empty() {
        commands.remove_resource::<alliance::Roster>();
    } else {
        commands.insert_resource(roster);
    }
    // The map's teams for its script: each map player on its team, and a played slot on the team the lobby gave it.
    if let Some(script) = script {
        let mut teams = crate::rules::map_teams(map);
        for g in &groups {
            let Some(name) = players.get(g.player).and_then(|p| p["name"].as_str()) else { continue };
            teams.iter_mut().for_each(|t| t.1.retain(|n| n != name));
            if let Some(t) = usize::try_from(g.team).ok().and_then(|i| teams.get_mut(i)) {
                t.1.push(name.to_string());
            }
        }
        script.script.set_teams(teams);
    }
    fleet.alliances = alliances;
    fleet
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

/// The map's bases, islands and wrecks the rules address, the same on every map (#939). Each object with an id is placed by its
/// class (`ClassKind`) and its Setup Island (`setup::Setups`), if the map's rules give one:
///
/// - a wreck (`..._Wrecked`) is scenery the rules address by its group (mission 6 teleports them and turns their collision off), of NO PLAYER;
/// - an island no Setup Island touches is NO PLAYER's: with guns (the volcanoes) it fires on every ship with perfect aim
///   (docs/re/volcanoes.md) and cannot be boarded; without, it stays scenery;
/// - a base (a class that takes an owner: the `Base_...` and armed asteroid classes), or any object a Setup Island names, belongs to the
///   Setup Island's 'Player/Owner', else to the map object's player (none: NO PLAYER, which never fires), and fights for that owner's
///   side in the alliance table; a capture or a rule's owner change moves it. It is boardable from the start until a 'Set Group/Unit
///   Boardable' rule says otherwise, with its Setup Island's 'Combat Strength' as boarding strength (without one it takes no part
///   in boarding). An armed class gives it guns and hit points (a gunless one, Convoy Raid's pirate stockade, still has its sections: mission 6
///   wins on its vitalToMission section), aimed and held by its Setup Island's gunnery and stance (`IslandSetup::UNSET` without one).
///
/// A base no Setup Island touches (mission 5's Grant and pirate base, 7's Regina, 8's Mining Camp) is still a rules unit: the rules
/// address it by its group for docking, owner and dockable changes, and mission 5's pirate base must be destroyed. PROVISIONAL: what
/// the original gives an object without a Setup Island (`IslandSetup::UNSET`).
fn spawn_bases(
    commands: &mut Commands,
    assets: &AssetServer,
    lib: &Library,
    objects: &[(Entity, serde_json::Value)],
    players: &[serde_json::Value],
    setups: &super::setup::Setups,
    table: &alliance::Alliances,
) {
    let arm = |commands: &mut Commands, e: Entity, class: usize, gunnery: combat::IslandGunnery| {
        let states = combat::spawn_guns(commands, assets, lib, e, class);
        commands.entity(e).insert((combat::ArmedBase { class }, combat::DamageFx::new(&lib.classes[class]), combat::Health::new(&lib.classes[class]), states, gunnery));
    };
    for (e, o) in objects {
        let ty = o["type"].as_str().unwrap_or_default();
        let id = o["id"].as_i64().unwrap_or(-1);
        let kind = lib.kind_of(ty);
        if kind.kind == SceneryKind::Wreck {
            commands.entity(*e).insert(campaign::MissionBase::new(id, alliance::NEUTRAL));
            continue;
        }
        let class = lib.classes.iter().position(|c| c.name == ty).filter(|&c| lib.classes[c].kind.armed);
        let setup = setups.island(id);
        if setup.is_none() && kind.kind == SceneryKind::Island {
            if let Some(class) = class.filter(|&c| !lib.classes[c].mounts.is_empty()) {
                commands.entity(*e).insert(campaign::MissionBase::new(id, alliance::NEUTRAL));
                arm(commands, *e, class, combat::IslandGunnery::default());
            }
            continue;
        }
        if setup.is_none() && !kind.takes_owner {
            continue;
        }
        // A Setup Island without 'Player/Owner' leaves the map object's player as the owner, whatever the class (no retail map has one).
        let takes_owner = kind.takes_owner || setup.is_some();
        let unset = super::setup::IslandSetup::UNSET;
        let setup = setup.unwrap_or(&unset);
        let owner = base_owner(o, players, setup.owner.as_deref(), takes_owner);
        commands.entity(*e).insert((campaign::MissionBase::new(id, table.side_or_neutral(&owner)), boarding::Boardable::base(ty, setup.strength.unwrap_or(0), true)));
        if let Some(class) = class {
            arm(commands, *e, class, setup.gunnery);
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
    let test = matches!(cfg.script, Some(crate::smoke::Script::FxTest | crate::smoke::Script::Target));
    let ring = |i: usize| {
        if cfg.try_weapon.is_some() {
            return super::try_weapon::target_spot(i);
        }
        let (a, d) = if test { (0.0, 70.0) } else { (0.9 + i as f32 * 0.9, 130.0 + 25.0 * i as f32) };
        Vec3::new(ops::cos(a) * d, 0.0, ops::sin(a) * d)
    };
    let fleet = ours.iter().enumerate().map(|(i, name)| (name, Side::Player, Vec3::new(40.0 * i as f32, 0.0, 0.0), 0.0, Some(i)));
    let enemies = cfg.enemies.iter().enumerate().map(|(i, name)| (name, Side::Enemy, ring(i), ops::atan2(ring(i).x, ring(i).z), None));
    let (mut command, mut first_target) = (None, None);
    for (name, side, pos, heading, slot) in fleet.chain(enemies).collect::<Vec<_>>() {
        let banner = namer.pick(lib, name);
        // Its unit name for the console: the banner's, as on a map without a script. A computer's ship placed without crew has the
        // Average generic crew, as on a map.
        let unit = banner.clone().unwrap_or_else(|| name.clone());
        let ship = FleetShip {
            class: name.clone(),
            side,
            pos,
            heading,
            banner,
            id: -1,
            unit,
            slot: slot.filter(|_| side == Side::Player),
            record: default(),
            generic: side != Side::Player,
            commander: (slot == Some(0)).then(crate::commands::PlayerId::default),
            lifeboat: false,
            colour: None,
            summary: None,
        };
        let unit = ship.unit.clone();
        let e = spawn_fleet_ship(commands, assets, lib, fxl, &super::setup::Setups::default(), ship);
        if cfg.try_weapon.is_some() {
            match (side, slot) {
                (Side::Player, Some(0)) => command = Some(e),
                // A try-weapon target (`try_weapon`): its Dummy stance keeps it from firing and from moving.
                (Side::Enemy, _) => {
                    commands.entity(e).insert(campaign::MissionShip { stance: crate::rules::Stance::Dummy, ..campaign::MissionShip::placed(-1, unit) });
                    first_target = first_target.or(Some(e));
                }
                _ => {}
            }
        }
    }
    // A try-weapon battle: the gun on every mount of the human's ship, which opens fire on the first target (`try_weapon::open_fire`).
    if let (Some(gun), Some(e)) = (&cfg.try_weapon, command) {
        commands.entity(e).insert(super::try_weapon::TryGun(gun.clone()));
        if let Some(t) = first_target {
            commands.entity(e).insert(super::try_weapon::FirstTarget(t));
        }
    }
}

/// The owner of a map's tower or camp: its Setup Island's 'Player/Owner' (`setup_owner`) when the map script names one, else the map
/// object's player when its class `takes_owner` (`ClassKind`; none, or a class that takes no owner: NO PLAYER). PROVISIONAL.
pub(super) fn base_owner(object: &serde_json::Value, players: &[serde_json::Value], setup_owner: Option<&str>, takes_owner: bool) -> String {
    let placed = || object["player"].as_u64().filter(|_| takes_owner).and_then(|i| players.get(i as usize)).and_then(|p| p["name"].as_str()).unwrap_or_default().to_string();
    setup_owner.map_or_else(placed, String::from)
}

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

/// The sky a battle on `map` (its `map.json`) draws: its `sky` without the retail `_LayerN` ending (`skybox_05_Layer1` ->
/// `skybox_05`; everything from the last `_Layer` on is dropped), `skybox_07` when the map names none. The battle draws the baked
/// cube `models/sky/<sky>_cube.png` when there is one (`view::hd_sky_file`), else the model `<sky>.glb`.
pub fn map_sky(map: Option<&serde_json::Value>) -> String {
    map.and_then(|m| m["sky"].as_str()).map_or_else(|| "skybox_07".into(), |s| s.rsplit_once("_Layer").map_or(s, |x| x.0).to_string())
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

#[cfg(test)]
mod relation_tests {
    use super::*;

    /// The bases of map `map` as `spawn_bases` places them (every object with an id, no models), with the map's alliance table.
    fn bases(map: &str) -> (App, alliance::Alliances) {
        let mut app = crate::testutil::asset_app();
        let lib = crate::testutil::lib();
        let script = crate::rules::BattleScript::load_id(map);
        let data = data::map_json(map).unwrap();
        let objects: Vec<(Entity, serde_json::Value)> =
            data["objects"].as_array().unwrap().iter().filter(|o| o.get("id").is_some()).map(|o| (app.world_mut().spawn(Transform::default()).id(), o.clone())).collect();
        let assets = app.world().resource::<AssetServer>().clone();
        let players = data["players"].as_array().cloned().unwrap_or_default();
        let table = script.script.alliances.clone();
        spawn_bases(&mut app.world_mut().commands(), &assets, &lib, &objects, &players, &super::super::setup::Setups::read(&script.data), &table);
        app.world_mut().flush();
        app.insert_resource(lib);
        (app, table)
    }

    /// #940 on maps with volcanoes and unowned islands (mission 8, Diablo Straight) and on mission 11's pirate base: every volcano and
    /// every island no player owns is NO PLAYER's, so the relation test never makes it hostile to anyone (a volcano aims by its own
    /// rule, `combat::islands::base_fire`); an island stance the original's table does not know scans nothing; a known one still does.
    #[test]
    #[ignore = "needs imported assets"]
    fn volcanoes_and_unowned_islands_are_no_players_and_unknown_stances_never_scan() {
        for map in ["mission08", "diablo_straight", "mission11"] {
            let (mut app, table) = bases(map);
            let lib = crate::testutil::lib();
            let mut q = app.world_mut().query::<(&campaign::MissionBase, Option<&combat::ArmedBase>, Option<&combat::IslandGunnery>)>();
            let found: Vec<_> = q.iter(app.world()).map(|(b, a, g)| (b.id, b.side, a.map(|a| lib.classes[a.class].clone()), g.copied())).collect();
            let sides: Vec<Side> = (0..=8).map(Side).chain([alliance::NEUTRAL]).collect();
            let volcanoes = found.iter().filter(|f| f.2.as_ref().is_some_and(|c| c.kind.kind == SceneryKind::Island)).count();
            assert!(map == "mission11" || volcanoes > 0, "{map}: armed volcanoes");
            for (id, side, class, gunnery) in &found {
                let island = class.as_ref().is_none_or(|c| c.kind.kind == SceneryKind::Island);
                if island && class.as_ref().is_none_or(|c| !c.name.starts_with("Base_")) {
                    assert_eq!(*side, alliance::NEUTRAL, "{map}: island {id} is NO PLAYER's");
                    assert!(sides.iter().all(|s| !table.hostile(*side, *s) && !table.hostile(*s, *side)), "{map}: island {id} is nobody's foe");
                }
                if let (Some(class), Some(g)) = (class, gunnery)
                    && class.kind.kind != SceneryKind::Island
                {
                    let expected = match (map, id) {
                        // The "AI STANCE" placeholder: no scanning (it fired before #940, once a rule hands it to the "Pirate base" player).
                        ("mission11", 389) => true,
                        _ => false,
                    };
                    assert_eq!(g.stance == combat::IslandStance::Unknown, expected, "{map}: base {id} ({})", class.name);
                }
            }
        }
    }
}
