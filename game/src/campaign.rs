//! Mission 1 setup: retail ship placements and the HUD text nodes. All behaviour comes from the data-driven rule interpreter in
//! rules.rs (World/SinglePlayer/Mission01.twt); this file only spawns the units and holds their mission state.
use crate::{Side, assets_dir, combat::Library, game_to_bevy};
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// The world state of one ship, as the rules read and change it; every ship has one (`Ship` requires it), with the original's
/// defaults: visible, no invulnerability, lifeboat creation off until a rule sets it, the stance its captain starts with. `id` is its
/// world object id (-1: none, a lobby-built or rule-spawned ship). Its owner is not here: a ship has one owner, `Ship::side`, and the
/// rules' player name of it is the alliance table's (`alliance::Alliances::owner`).
#[derive(Component)]
pub struct MissionShip {
    pub id: i64,
    pub name: String,
    pub hold_fire: bool,
    pub invuln: f32,
    pub visible: bool,
    pub stance: rules::Stance,
    /// The unit the script's attack order (`attack`) names now, for the captain (`ship::ai`).
    pub ordered: Option<Entity>,
    pub attack: Vec<String>,
    pub flag: String,
    pub banner: String,
    pub looping: Option<Vec<Vec3>>,
    /// Moving on a script order ('to end' path or chase): halt once it runs out instead of sailing on (docs/re/movement.md).
    pub stop_at_end: bool,
    /// Per-ship 'Create Lifeboats' flag (rule `Set Lifeboat Creation State`): false until a rule sets it. Mission-start saves restart
    /// the mission, so the rules re-apply it and nothing else needs to persist it.
    pub create_lifeboats: bool,
    /// 'Set Group/Unit Border Zone': the volume the ship is leashed to, and the 'Return Point' it heads for when outside.
    pub border: Option<String>,
    pub return_point: Option<Vec3>,
    /// 'Set Group/Unit AI Captain' Captain_Human: no captain AI of its own; it takes the human fleet's orders.
    pub human: bool,
    /// 'Set Group/Unit Warning Shot Mode': its shells do no damage (mission 5's dummy charge).
    pub warning_shots: bool,
    /// 'GroupA to Ram GroupB': its attack order is flown bow-on at emergency speed.
    pub ram: bool,
    /// The course it was on when a tow took it; it sails on from there once the tow ends (`rules::systems` AI).
    pub towed_course: Option<Vec<Vec3>>,
    /// Not retail: the standing order of the mission rule `OP Follow Group` (`rules::systems` mission AI keeps the station).
    pub follow: Option<rules::FollowOrder>,
    /// The current throttle a rule last set ('Set Group Throttle Percent'): the ship sails at it while its captain has no target and
    /// no path end or follow order sets one. It is no cap: a captain's attack throttle or a path end replaces it while they act.
    pub throttle: Option<f32>,
}
use crate::rules;
impl Default for MissionShip {
    /// A ship the rules can address, with nothing ordered yet: visible, no world object, no flags.
    fn default() -> Self {
        MissionShip {
            id: -1,
            name: String::new(),
            hold_fire: false,
            invuln: 0.0,
            visible: true,
            stance: rules::Stance::default(),
            ordered: None,
            attack: Vec::new(),
            flag: String::new(),
            banner: String::new(),
            looping: None,
            stop_at_end: false,
            create_lifeboats: false,
            border: None,
            return_point: None,
            human: false,
            warning_shots: false,
            ram: false,
            towed_course: None,
            follow: None,
            throttle: None,
        }
    }
}
impl MissionShip {
    /// A placed ship: world object `id` named `name`, everything else at its default.
    pub fn placed(id: i64, name: String) -> Self {
        MissionShip { id, name, ..default() }
    }
}
/// A base, island or wreck that rules can address: `id` its world object id, `side` its one owner (the player's side in the alliance
/// table; `NEUTRAL` for NO PLAYER, `scenario::HOSTILE_TO_ALL` for a volcano), which a capture or a 'Set Group/Unit Owner' changes,
/// and `start` its owner before any capture: the one it started with, or a later rule's (a base whose owner differs from it was
/// captured, for the skirmish end rules; a rule's hand-over is no capture, PROVISIONAL).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MissionBase {
    pub id: i64,
    pub side: Side,
    pub start: Side,
}
impl MissionBase {
    pub fn new(id: i64, side: Side) -> Self {
        MissionBase { id, side, start: side }
    }
    pub fn unit(&self, e: Entity, tf: &Transform, damage: f32, table: &crate::alliance::Alliances) -> rules::Unit {
        rules::Unit { owner: table.owner(self.side).as_str().into(), damage, ..rules::Unit::new(e, self.id, tf.translation) }
    }
}
#[derive(Resource, Default)]
pub struct CampaignPoints {
    pub total: u32,
    /// Retail availability lists, distinct from purchased crew and equipped guns.
    pub crew: Vec<String>,
    pub arms: Vec<String>,
    /// What the Crew and Arms screens open now offer: the mission's own lists (`crew_pool`, `arms_pool`), when it authors them. Not
    /// saved and not part of the roster: what is merely offered crews no gun.
    pub offer: Option<(Vec<String>, Vec<String>)>,
    pub outfit: crate::crew_arms::Outfit,
    /// Mission-start saves may carry purchases funded by points that the replay has not earned yet.
    replay_debt: u32,
    mission: String,
    last_score: u32,
}

impl CampaignPoints {
    /// The crew the screens offer: the mission's list while it authors one, else the availability list.
    pub fn offered_crew(&self) -> &[String] {
        self.offer.as_ref().map_or(&self.crew, |o| &o.0)
    }
    /// The guns the screens offer, as `offered_crew`.
    pub fn offered_arms(&self) -> &[String] {
        self.offer.as_ref().map_or(&self.arms, |o| &o.1)
    }
    pub fn load() -> Self {
        campaign_points_path().map_or_else(Self::default, Self::load_from)
    }

    fn load_from(path: std::path::PathBuf) -> Self {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Value>(&json) {
                Ok(v) if v.is_u64() => Self { total: v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0), ..Self::default() },
                Ok(v) if v.is_object() => Self {
                    total: v["points"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
                    crew: string_list(&v["crew"]),
                    arms: string_list(&v["arms"]),
                    outfit: crate::crew_arms::Outfit::from_json(&v["outfit"]),
                    replay_debt: v["replay_debt"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
                    ..Self::default()
                },
                Ok(_) => Self::default(),
                Err(err) => {
                    warn!("invalid campaign points save: {err}");
                    Self::default()
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                warn!("could not read campaign points save: {err}");
                Self::default()
            }
        }
    }

    /// Total at the start of `mission`: what a save made now must restore, so replaying does not count the mission's points twice.
    pub fn snapshot(&self, name: &str, mission: &str) -> CampaignSave {
        let earned = if self.mission == mission { self.last_score } else { 0 };
        CampaignSave {
            name: name.into(),
            mission: mission.into(),
            points: self.total.saturating_sub(earned),
            crew: self.crew.clone(),
            arms: self.arms.clone(),
            outfit: self.outfit.clone(),
            replay_debt: earned.saturating_add(self.replay_debt).saturating_sub(self.total),
            saved: None,
        }
    }

    pub fn restore(&mut self, s: &CampaignSave) {
        *self = Self { total: s.points, crew: s.crew.clone(), arms: s.arms.clone(), outfit: s.outfit.clone(), replay_debt: s.replay_debt, ..Self::default() };
        self.save();
    }

    pub fn record(&mut self, mission: &str, score: u32) {
        if self.record_score(mission, score) > 0 {
            self.save();
        }
    }

    fn record_score(&mut self, mission: &str, score: u32) -> u32 {
        if self.mission != mission {
            self.mission = mission.to_owned();
            self.last_score = 0;
        }
        let added = score.saturating_sub(self.last_score);
        let repaid = added.min(self.replay_debt);
        self.replay_debt -= repaid;
        self.total = self.total.saturating_add(added - repaid);
        self.last_score = score;
        added
    }

    fn save(&self) {
        if let Err(err) = self.persist() {
            warn!("could not save campaign points: {err}");
        }
    }

    pub fn persist(&self) -> Result<(), String> {
        self.save_to(campaign_points_path().ok_or("no user data directory")?).map_err(|e| e.to_string())
    }

    fn save_to(&self, path: std::path::PathBuf) -> std::io::Result<()> {
        let parent = path.parent().ok_or_else(|| std::io::Error::other("no parent directory"))?;
        std::fs::create_dir_all(parent)?;
        let temp = path.with_extension("json.tmp");
        let v = serde_json::json!({"points": self.total, "crew": self.crew, "arms": self.arms, "outfit": self.outfit.to_json(), "replay_debt": self.replay_debt});
        std::fs::write(&temp, serde_json::to_string_pretty(&v)?)?;
        std::fs::rename(temp, path)
    }
}

/// Per-user data (imported assets, saves, settings): `$XDG_DATA_HOME/openprocyon` (Linux default `~/.local/share`),
/// `%APPDATA%\openprocyon` on Windows.
pub fn user_dir() -> Option<std::path::PathBuf> {
    let var = |name| std::env::var_os(name).map(std::path::PathBuf::from);
    user_dir_from(var("XDG_DATA_HOME"), var("HOME"), var("APPDATA"), cfg!(windows), |p| p.is_dir())
}

/// `user_dir` from its environment. On Windows `%APPDATA%` comes before `HOME`, which shells such as Git Bash set; a
/// `~/.local/share/openprocyon` made that way stays in use while no `%APPDATA%\openprocyon` exists (assets and saves kept).
fn user_dir_from(
    xdg: Option<std::path::PathBuf>,
    home: Option<std::path::PathBuf>,
    appdata: Option<std::path::PathBuf>,
    windows: bool,
    exists: impl Fn(&std::path::Path) -> bool,
) -> Option<std::path::PathBuf> {
    let home = home.map(|h| h.join(".local/share").join("openprocyon"));
    let appdata = appdata.map(|a| a.join("openprocyon"));
    if let Some(xdg) = xdg {
        return Some(xdg.join("openprocyon"));
    }
    if !windows {
        return home.or(appdata);
    }
    match (appdata, home) {
        (Some(a), Some(h)) if !exists(&a) && exists(&h) => Some(h),
        (a, h) => a.or(h),
    }
}

fn campaign_points_path() -> Option<std::path::PathBuf> {
    Some(user_dir()?.join("campaign-points.json"))
}

/// A campaign save: a mission-start checkpoint plus the campaign counters carried into it (retail saves are full world snapshots,
/// see docs/re/scoring-saves.md; the rule/ship state of a running mission is not snapshotted yet, loading restarts the mission).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CampaignSave {
    pub name: String,
    pub mission: String,
    pub points: u32,
    pub crew: Vec<String>,
    pub arms: Vec<String>,
    pub outfit: crate::crew_arms::Outfit,
    pub replay_debt: u32,
    /// Not retail: for the Load Campaign columns and Continue, when its file was last written (the file's modification time, not
    /// stored in it); `None` for a save not read from a file.
    pub saved: Option<std::time::SystemTime>,
}

pub fn string_list(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

impl CampaignSave {
    fn from_json(v: &Value) -> Option<Self> {
        let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let mission = v["mission"].as_str()?.to_owned();
        if !is_mission(Some(&mission)) {
            return None;
        }
        Some(Self {
            name: v["name"].as_str()?.into(),
            mission,
            points: u32::try_from(v["points"].as_u64()?).ok()?,
            crew: list("crew"),
            arms: list("arms"),
            outfit: crate::crew_arms::Outfit::from_json(&v["outfit"]),
            replay_debt: v["replay_debt"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0),
            saved: None,
        })
    }
    fn to_json(&self) -> Value {
        serde_json::json!({"name": self.name, "mission": self.mission, "points": self.points, "crew": self.crew, "arms": self.arms, "outfit": self.outfit.to_json(), "replay_debt": self.replay_debt})
    }
}

/// Saves the Load screen offers: the shipped mission-start saves (`assets/saves`, read-only) by name, then the player's own
/// (`<data dir>/openprocyon/saves`), newest first. The flag is true for shipped ones.
pub fn list_saves() -> Vec<(CampaignSave, bool)> {
    let read = |dir: std::path::PathBuf, shipped| {
        let mut v: Vec<_> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let mut save = CampaignSave::from_json(&crate::data::try_json(&e.path())?)?;
                save.saved = e.metadata().and_then(|m| m.modified()).ok();
                Some((save, shipped))
            })
            .collect();
        v.sort_by(|a, b| if shipped { a.0.name.cmp(&b.0.name) } else { b.0.saved.cmp(&a.0.saved).then_with(|| a.0.name.cmp(&b.0.name)) });
        v
    };
    let mut all = read(assets_dir().join("saves"), true);
    all.extend(user_dir().into_iter().flat_map(|d| read(d.join("saves"), false)));
    all
}

/// A file name from user input: only letters, digits, space, `-`, `_` and brackets survive, so a name cannot escape its folder.
pub fn clean_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| c.is_alphanumeric() || " -_()".contains(*c)).collect();
    clean.trim().to_string()
}

/// Player save file for `name`.
fn save_path(name: &str) -> Option<std::path::PathBuf> {
    let clean = clean_name(name);
    (!clean.is_empty()).then(|| user_dir().map(|d| d.join("saves").join(format!("{clean}.json"))))?
}

pub fn write_save(s: &CampaignSave) -> Result<(), String> {
    let path = save_path(&s.name).ok_or("invalid save name")?;
    let temp = path.with_extension("tmp"); // write then rename: a crash never leaves a truncated save
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|()| std::fs::write(&temp, serde_json::to_string_pretty(&s.to_json()).unwrap()))
        .and_then(|()| std::fs::rename(&temp, &path))
        .map_err(|e| e.to_string())
}

pub fn delete_save(name: &str) {
    if let Some(p) = save_path(name) {
        let _ = std::fs::remove_file(p);
    }
}

/// The campaign chain being played (#939): what the next/restart flow and the campaign saves read. It exists only while a mission of
/// the campaign is the battle (a retail mission, a tutorial or a mod's custom mission: a map launched from its `mission.json`), from
/// its spawn (`spawn`) to the next battle start or the way back to the menus. What kind of map the battle is lives in
/// `scenario::Battle`, its script in `rules::BattleScript`.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct CampaignRun {
    /// The mission being played ("mission03", "tutorial", a custom mission's id).
    pub mission: String,
    /// `--ship`: the class the human's own ship became for a play-test of this one mission (its points do not count, and the next
    /// mission starts without it).
    pub ship: Option<String>,
}
impl CampaignRun {
    /// Whether this run's victory points count toward the campaign total: a retail mission, played without `--ship` (tutorials and
    /// mods' custom missions run the same interpreter but do not count).
    pub fn scores(&self) -> bool {
        is_campaign(&self.mission) && self.ship.is_none()
    }
}
/// True when `map` names a scripted world (a campaign mission "mission01"... or a tutorial), as opposed to a skirmish map.
pub fn is_mission(map: Option<&str>) -> bool {
    map.is_some_and(|m| assets_dir().join(format!("maps/{m}/mission.json")).exists())
}

/// The retail campaign's missions "mission01".."mission13": the only ones whose victory points count toward the campaign total.
pub fn is_campaign(id: &str) -> bool {
    id.strip_prefix("mission").is_some_and(|n| n.len() == 2 && n.parse::<u32>().is_ok())
}

/// The mission after `id`, if it is exported: the next retail mission ("mission02" -> "mission03"), or the next custom mission of
/// the same mod campaign (`custom_missions`).
pub fn next(id: &str) -> Option<String> {
    if is_campaign(id) {
        let n: u32 = id["mission".len()..].parse().ok()?;
        return Some(format!("mission{:02}", n + 1)).filter(|m| is_mission(Some(m)));
    }
    next_custom(custom_missions(), id)
}

/// Not retail: the campaign counters (`OP Set Campaign Counter`) each custom mission handed on when it was won, kept in memory for the
/// session (not saved). A mission starts with what the mission before it in the same mod campaign handed on; a mission that was lost or
/// restarted hands on nothing, so a replay starts from the same values as the first try.
#[derive(Resource, Default)]
pub struct CampaignValues {
    handed_on: HashMap<String, HashMap<String, f32>>,
}
impl CampaignValues {
    /// What a mission starts with: the values the previous mission of its campaign handed on (none for the first mission, a retail
    /// mission, or when that one was never won in this session).
    pub fn incoming(&self, id: &str) -> HashMap<String, f32> {
        self.incoming_in(custom_missions(), id)
    }
    pub(crate) fn incoming_in(&self, list: &[CustomMission], id: &str) -> HashMap<String, f32> {
        let Some(i) = list.iter().position(|m| m.id == id).filter(|i| *i > 0) else { return HashMap::new() };
        let before = &list[i - 1];
        if before.campaign != list[i].campaign {
            return HashMap::new();
        }
        self.handed_on.get(&before.id).cloned().unwrap_or_default()
    }
    /// A won mission hands its values on (replacing what it handed on before).
    pub fn commit(&mut self, id: &str, values: HashMap<String, f32>) {
        self.handed_on.insert(id.into(), values);
    }
}

/// Not retail: a mission a mod adds. Its map id, the map's name and description, and the campaign it belongs to (its mod).
#[derive(Clone, Debug, PartialEq)]
pub struct CustomMission {
    pub id: String,
    pub name: String,
    pub description: String,
    /// The mod's `name` (folder name when it has none): each mod is one campaign.
    pub campaign: String,
}

/// Not retail: `id` is a mission one of this launch's mods adds (`custom_missions`): the places that read keys only custom missions have
/// (a map's `mines`) ask this, so retail missions and the tutorials are never affected.
pub fn is_custom(id: &str) -> bool {
    is_custom_in(custom_missions(), id)
}
fn is_custom_in(list: &[CustomMission], id: &str) -> bool {
    list.iter().any(|m| m.id == id)
}

/// The custom missions of this launch's mods (`modding::active`), read once.
pub fn custom_missions() -> &'static [CustomMission] {
    static LIST: std::sync::OnceLock<Vec<CustomMission>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| custom_missions_in(crate::modding::active(), &assets_dir().join("maps")))
}

/// Every `maps/<id>/mission.json` in `mods` (in load order), grouped by mod. A mod's missions play in the order of its `mod.json`
/// `"missions": [ids]` (the rest after, by id). Retail ids (`missionNN`, the tutorials) are left out: a mod's copy replaces the
/// retail mission in the retail campaign. When two mods add the same id the later one wins, as in the overlay. Names and
/// descriptions come from the overlaid `maps` root (`map.json` `name`, `description`).
pub fn custom_missions_in(mods: &[std::path::PathBuf], maps: &std::path::Path) -> Vec<CustomMission> {
    let mut out: Vec<CustomMission> = vec![];
    for dir in mods {
        let meta = crate::data::try_json(&dir.join("mod.json")).unwrap_or_default();
        let folder = dir.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
        let campaign = meta["name"].as_str().filter(|s| !s.is_empty()).map_or(folder, String::from);
        let order = string_list(&meta["missions"]);
        let mut ids: Vec<String> = std::fs::read_dir(dir.join("maps"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("mission.json").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|id| !is_campaign(id) && !matches!(id.as_str(), "tutorial" | "basic_tutorial"))
            .collect();
        ids.sort_by_key(|id| (order.iter().position(|o| o == id).unwrap_or(usize::MAX), id.clone()));
        for id in ids {
            out.retain(|m| m.id != id);
            let map = crate::data::try_json(&maps.join(&id).join("map.json")).map(|v| crate::data::MapDoc::from_value(&v)).unwrap_or_default();
            let name = Some(map.name_or_empty().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone());
            out.push(CustomMission { id, name, description: map.description_or_empty().to_string(), campaign: campaign.clone() });
        }
    }
    out
}

/// The custom mission after `id` in the same campaign, if any.
fn next_custom(list: &[CustomMission], id: &str) -> Option<String> {
    let i = list.iter().position(|m| m.id == id)?;
    list.get(i + 1).filter(|n| n.campaign == list[i].campaign).map(|n| n.id.clone())
}

#[cfg(test)]
pub fn load() -> rules::BattleScript {
    load_id("mission01")
}

/// Not retail: debug launch options (`--fire-rule`, `--start-at`), set once by `run` and applied to every script loaded: a campaign mission's
/// (`try_load_id`) and a skirmish map's (`rules::skirmish::load`).
static START: std::sync::OnceLock<(Vec<String>, Option<(f32, f32)>)> = std::sync::OnceLock::new();
/// Hands the debug launch options to a script about to run: a campaign mission's or a skirmish map's (`rules::skirmish::load`). The first
/// `step` consumes them (`Script::fire_start_rules`).
pub fn apply_start(script: &mut rules::Script) {
    apply_start_options(script, START.get());
}
/// `apply_start` with the options given (a test's; the real ones are process-wide).
pub fn apply_start_options(script: &mut rules::Script, options: Option<&(Vec<String>, Option<(f32, f32)>)>) {
    if let Some((rules, at)) = options {
        (script.start_rules, script.start_at) = (rules.clone(), *at);
    }
}
/// Whether `--fire-rule` or `--start-at` was given.
pub fn start_requested() -> bool {
    START.get().is_some_and(|(rules, at)| !rules.is_empty() || at.is_some())
}
pub fn set_start(rules: Vec<String>, at: Option<(f32, f32)>) {
    let _ = START.set((rules, at));
}

/// The findings of `rules::cli::report_lines` for a mission of mod `from`, each prefixed with the mod: what `load_id` logs.
fn check_log_lines(id: &str, from: &str, dir: &std::path::Path) -> Vec<String> {
    rules::cli::report_lines(id, dir).into_iter().map(|l| format!("mod {from}: {l}")).collect()
}

/// `mission.json` and `media.json` of a map folder; the error names the file and the mod that provides it.
fn read_mission_files(dir: &std::path::Path) -> Result<(Value, Value), String> {
    let from = ["mission", "media", "map"].iter().find_map(|n| crate::data::mod_of(&dir.join(format!("{n}.json"))));
    let read = |name: &str| crate::data::load_as::<Value>(&dir.join(format!("{name}.json")), from.as_deref()).map_err(|e| e.to_string());
    Ok((read("mission")?, read("media")?))
}

/// The files of the map folder `dir` that belong to its mission, not to its map: `mission.json` ([`read_mission_files`] reads it), and
/// `media.json` unless the folder has a skirmish `script.json`, whose script reads `media.json` too (`rules::skirmish`). The rest of
/// the folder is the map's: `map.json`, `script.json`, `backdrop.png`, and the `speech/` files (found by name in any map's folder, so
/// not tied to one mission).
pub fn mission_files(dir: &std::path::Path) -> Vec<&'static str> {
    if dir.join("script.json").is_file() { vec!["mission.json"] } else { vec!["mission.json", "media.json"] }
}

/// `try_load_id` for callers that cannot go on without the mission (the retail missions in tests).
pub fn load_id(id: &str) -> rules::BattleScript {
    try_load_id(id).unwrap_or_else(|e| panic!("{e}"))
}

/// Loads `maps/<id>/mission.json` and `media.json`, or says which file (and which mod provides it) is missing or invalid.
pub fn try_load_id(id: &str) -> Result<rules::BattleScript, String> {
    let (data, media) = read_mission_files(&assets_dir().join(format!("maps/{id}")))?;
    // A mission a mod adds or overrides is checked like `--check-mission` does; retail missions are not re-checked at load.
    let file = assets_dir().join(format!("maps/{id}/mission.json"));
    if let (Some(from), Some(dir)) = (crate::data::mod_of(&file), file.parent()) {
        for line in check_log_lines(id, &from, dir) {
            eprintln!("{line}");
        }
    }
    let mut script = rules::Script::new(&data, media);
    script.mission = true;
    // The map's teams, as on every map: a team condition counts the team's players (mission 6's capture rule).
    script.set_teams(crate::data::map_json(id).map(|m| rules::map_teams(&m)).unwrap_or_default());
    // The scripted opening NIS (briefing.rs) only exists for mission 1; later missions start at once and run their own NIS rules.
    // A mod's `mission01` without the data it reads starts without the opening.
    script.briefing_opening = id == "mission01"
        && match crate::briefing::opening_problem(&data) {
            None => true,
            Some(why) => {
                eprintln!("error: mod {}: maps/mission01/mission.json: {why}; the mission starts without the scripted opening", crate::data::mod_of(&file).unwrap_or_default());
                false
            }
        };
    apply_start(&mut script);
    Ok(rules::BattleScript { opening: script.briefing_opening.then(default), ..rules::BattleScript::new(id, data, script) })
}

/// `bases`: the map's scenery entities with their exported object records (id, type); those that a rule sets up become `MissionBase`s.
/// `ship`: `--ship` from the command line, the class the human's own ship becomes (`human_ship`).
pub fn spawn(commands: &mut Commands, assets: &AssetServer, lib: &Library, fxl: &crate::fx::FxLib, id: &str, bases: &[(Entity, Value)], ship: Option<&str>) {
    let mission = match try_load_id(id) {
        Ok(m) => m,
        Err(why) => {
            eprintln!("error: {why}; the mission cannot start, back to the main menu");
            commands.queue(|world: &mut World| world.resource_mut::<NextState<crate::menu::Screen>>().set(crate::menu::Screen::Main));
            return;
        }
    };
    let setups = crate::scenario::setup::Setups::read(&mission.data);
    for (e, o) in bases {
        // Wrecked hulls are scenery the rules address by their TWT group (mission 6 teleports them and turns their collision off).
        let kind = lib.kind_of(o["type"].as_str().unwrap_or_default());
        if kind.kind == crate::scenario::SceneryKind::Wreck {
            commands.entity(*e).insert(MissionBase::new(o["id"].as_i64().unwrap_or(-1), crate::alliance::NEUTRAL));
            continue;
        }

        // A base no rule sets up (mission 5's Grant and pirate base, 7's Regina, 8's Mining Camp) is still a rules unit with its class's guns
        // and hit points: the rules address it by its TWT group for docking, owner and dockable changes, and mission 5's pirate base must be
        // destroyed. It belongs to the map object's player (none: NO PLAYER, and it shoots nobody) until a rule gives it another. What
        // counts as a base here is a class that takes an owner (`ClassKind::takes_owner`: the `Base_...` and armed asteroid classes), never an island.
        // PROVISIONAL: default gunnery (no skill level).
        let placed = o["player"].as_u64().and_then(|i| mission.data["players"].get(i as usize)).and_then(Value::as_str).unwrap_or_default().to_string();
        // A setup without 'Player/Owner' leaves the map object's player as the owner (no retail mission has one).
        let setup = o["id"].as_i64().and_then(|id| setups.island(id)).map(|s| (s.owner.clone().unwrap_or_else(|| placed.clone()), s.strength.unwrap_or(0), s.gunnery));
        let unset_base = || (placed.clone(), 0, crate::combat::IslandGunnery { accuracy: 1.0, silent: false, neutral: false });
        let Some((owner, combat, gunnery)) = setup.or_else(|| (kind.takes_owner && kind.kind != crate::scenario::SceneryKind::Island).then(unset_base)) else {
            // Most volcanoes have no setup rule; they still fire (docs/re/volcanoes.md).
            if let Some(class) = o["type"].as_str().filter(|t| t.starts_with("Island_Volcano")).and_then(|t| lib.classes.iter().position(|c| c.name == t)) {
                commands.entity(*e).insert(MissionBase::new(o["id"].as_i64().unwrap_or(-1), crate::alliance::NEUTRAL));
                let states = crate::combat::spawn_guns(commands, assets, lib, *e, class);
                commands.entity(*e).insert((
                    crate::combat::ArmedBase { class },
                    crate::combat::DamageFx::new(&lib.classes[class]),
                    crate::combat::Health::new(&lib.classes[class]),
                    states,
                    crate::combat::IslandGunnery { accuracy: 0.0, silent: false, neutral: false },
                ));
            }
            continue;
        };
        commands.entity(*e).insert(MissionBase::new(o["id"].as_i64().unwrap_or(-1), mission.script.alliances.side_or_neutral(&owner)));
        // A base can be boarded from the start, as on every map, until a 'Set Group/Unit Boardable' rule says otherwise; its 'Combat
        // Strength' is what the boarders must wear down (none: it takes no part in boarding).
        commands.entity(*e).insert(crate::boarding::Boardable::base(o["type"].as_str().unwrap_or_default(), combat, true));
        // Island gun towers: a `Base_*` class with mounts makes the base a shooter and a target (combat::base_fire); a class that is
        // not armed (`ClassKind::armed`) stays scenery, as in skirmish.
        if let Some(class) = lib.classes.iter().position(|c| Some(c.name.as_str()) == o["type"].as_str()).filter(|&c| lib.classes[c].kind.armed) {
            let states = crate::combat::spawn_guns(commands, assets, lib, *e, class);
            commands.entity(*e).insert((
                crate::combat::ArmedBase { class },
                crate::combat::Health::new(&lib.classes[class]),
                states,
                crate::combat::DamageFx::new(&lib.classes[class]),
                gunnery,
            ));
        }
    }
    let mut ships: Vec<Value> = mission.data["ships"].as_array().cloned().unwrap_or_else(|| {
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
    // A lifeboat class would spawn the command ship as a lifeboat, outside the fleet.
    let ship = ship.filter(|c| {
        let boat = lib.classes.iter().any(|k| k.is_lifeboat && k.name == *c);
        if boat {
            error!("--ship {c}: a lifeboat cannot be the command ship; the mission's own ship is used");
        }
        !boat
    });
    let primary_id = human_ship(&mut ships, &mission.data["player_start"], ship);
    commands.queue(move |w: &mut World| {
        w.resource_mut::<crate::ship::Fleets>().local = Side::Player;
        crate::commands::Players::single(w);
    });
    for (slot, s) in ships.iter().enumerate() {
        let id = s["id"].as_i64().unwrap();
        let primary = id == primary_id;
        // Jim spawns at his placed position and drives the retail 'Jim Arriving @ Start of Mission' path (rule 1).
        let pos = game_to_bevy(&s["pos"]);
        let forward = crate::scenario::game_rotation(&s["rot"]) * Vec3::NEG_Z;
        let heading = crate::geom::heading_of(forward);
        let owner: crate::names::Owner = s["group"].as_str().unwrap_or("").into();
        // Each ship fights for its owner's side in the alliance table (a lifeboat for the human's; mission_ai follows owner changes).
        let boat = lib.classes.iter().any(|c| c.is_lifeboat && Some(c.name.as_str()) == s["type"].as_str());
        let side = if boat { Side::Player } else { mission.script.alliances.side_or_neutral(&owner) };
        let e = crate::spawn_ship(commands, assets, lib, fxl, s["type"].as_str().unwrap(), side, pos, heading, None);
        commands.entity(e).insert((crate::ship::FleetMember(slot), MissionShip::placed(id, s["name"].as_str().unwrap_or_default().into())));
        // A pre-placed lifeboat (mission 4) is a real one, found by the class flag; it is not part of any fleet roster.
        if boat {
            commands.entity(e).insert(crate::lifeboats::Lifeboat { owner: s["group"].as_str().unwrap_or("").into() }).remove::<crate::ship::FleetMember>();
        }
        // Setup Ship: 'Crew Skill Level' and 'Boardable' (a ship without one: an Average crew that cannot be boarded). The human's ships
        // take their crew and arms record from the campaign roster afterwards (`crew_arms::campaign_records`).
        let setup = setups.ship(id).unwrap_or(crate::scenario::setup::ShipSetup { skill: crate::boarding::Skill::Average, boardable: false });
        let record = setup.apply(commands, e, s["type"].as_str().unwrap_or_default(), default(), boat || side != Side::Player);
        commands.entity(e).insert(record);
        if primary && side == Side::Player {
            commands.entity(e).insert(crate::commands::Commander::default());
        }
    }
    crate::environment::spawn(commands, assets, &mission.data, false);
    // Not retail: the campaign counters the mission before this one in the mod's campaign handed on.
    let id = mission.map.clone();
    // The battle's alliance table starts as the mission's (its allied player pairs); the rule update lends it back to the script.
    let mut mission = mission;
    commands.insert_resource(std::mem::take(&mut mission.script.alliances));
    commands.insert_resource(mission);
    commands.insert_resource(CampaignRun { mission: id.clone(), ship: ship.map(String::from) });
    commands.queue(move |w: &mut World| {
        let values = w.get_resource::<CampaignValues>().map(|c| c.incoming(&id)).unwrap_or_default();
        if let Some(mut m) = w.get_resource_mut::<rules::BattleScript>() {
            m.script.set_campaign_values(values);
        }
    });
}

/// Picks the human's own ship among a mission's `ships` (those with a known class and an id) and returns its world-object id: the
/// ship of the player group (`player_start.name`) flagged primary; if none is (missions 9, 13), the group's first; else a stand-in
/// of the default ship pushed at the player start (id -1).
/// `class` (`--ship` on the command line, a play-test) replaces that one ship's class. Its id, name, group, position and the mission's
/// per-id setup (crew skill, boardable) stay, so the rules and tasks still address it; what is fitted to it comes from the new class
/// (campaign fits are kept per class and name, so a saved fit of the old hull does not apply: the new class's stock guns and default
/// crew, plus the command crew every command ship gets). An unknown class is not checked here: spawning it stops the game with the
/// same "unknown ship" message as `--ship` on a skirmish map.
pub fn human_ship(ships: &mut Vec<Value>, start: &Value, class: Option<&str>) -> i64 {
    let group = &start["name"];
    let found =
        [|s: &Value, g: &Value| s["primary"] == true && s["group"] == *g, |s: &Value, g: &Value| s["group"] == *g].iter().find_map(|p| ships.iter().position(|s| p(s, group)));
    let index = found.unwrap_or_else(|| {
        warn!("mission has no player ship; spawning a stand-in {} at the start point", crate::ship::DEFAULT_SHIP);
        let f = &start["forward"];
        let rot = serde_json::json!([f[1], -f[0].as_f64().unwrap_or(0.0), 0.0, f[0], f[1], 0.0, 0.0, 0.0, 1.0]);
        ships.push(serde_json::json!({"id": -1, "type": crate::ship::DEFAULT_SHIP, "pos": start["start"], "rot": rot, "name": "RLS Stand-in", "group": group}));
        ships.len() - 1
    });
    if let Some(class) = class {
        info!("--ship: the mission's command ship, a {}, becomes a {class}", ships[index]["type"].as_str().unwrap_or_default());
        ships[index]["type"] = class.into();
    }
    ships[index]["id"].as_i64().unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_mod_mission_with_a_bad_rule_is_reported_with_its_file_and_mod() {
        let dir = std::env::temp_dir().join(format!("procyon-modmission-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rules = json!({"players": [], "rules": [{"name": "R", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "Nonsense"}]}]});
        std::fs::write(dir.join("mission.json"), rules.to_string()).unwrap();
        let lines = super::check_log_lines("mymission", "my-mod", &dir);
        assert!(lines.iter().all(|l| l.starts_with("mod my-mod: mymission")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("mymission/mission.json: ERROR: rule \"R\"") && l.contains("unknown action Type")), "{lines:?}");
        assert!(lines.last().is_some_and(|l| l.ends_with("errors, 1 warnings") || l.contains(" errors, ")), "a count line closes the report: {lines:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `--ship` on a mission map: exactly the human's own ship changes class, keeping what the rules address it by.
    #[test]
    fn ship_flag_replaces_the_class_of_the_humans_own_ship_only() {
        let start = json!({"name": "Navy", "start": [1.0, 2.0, 0.0], "forward": [0.0, 1.0, 0.0]});
        let ship = |id: i64, group: &str, primary: bool| json!({"id": id, "type": "Ship_A", "name": format!("S{id}"), "group": group, "pos": [id, 0, 0], "primary": primary});
        // The primary of the player group, not the group's first nor another group's primary.
        let mut ships = vec![ship(1, "Pirates", true), ship(2, "Navy", false), ship(3, "Navy", true)];
        assert_eq!(super::human_ship(&mut ships, &start, Some("Ship_B")), 3);
        assert_eq!(ships.iter().map(|s| s["type"].as_str().unwrap()).collect::<Vec<_>>(), ["Ship_A", "Ship_A", "Ship_B"]);
        assert_eq!((ships[2]["name"].as_str(), &ships[2]["group"], &ships[2]["pos"]), (Some("S3"), &json!("Navy"), &json!([3, 0, 0])));
        // No primary: the group's first. No flag: nothing changes.
        let mut ships = vec![ship(1, "Pirates", true), ship(2, "Navy", false), ship(4, "Navy", false)];
        let before = ships.clone();
        assert_eq!(super::human_ship(&mut ships, &start, None), 2);
        assert_eq!(ships, before);
        assert_eq!(super::human_ship(&mut ships, &start, Some("Ship_B")), 2);
        assert_eq!(ships[1]["type"], "Ship_B");
        assert_eq!(ships[2]["type"], "Ship_A");
        // No ship of the player group: the stand-in at the start point takes the class (without the flag it is the default ship).
        let mut ships = vec![ship(1, "Pirates", true)];
        assert_eq!(super::human_ship(&mut ships, &start, None), -1);
        assert_eq!((ships[1]["type"].as_str(), &ships[1]["pos"]), (Some(crate::ship::DEFAULT_SHIP), &start["start"]));
        let mut ships = vec![ship(1, "Pirates", true)];
        assert_eq!(super::human_ship(&mut ships, &start, Some("Ship_B")), -1);
        assert_eq!((ships[1]["type"].as_str(), &ships[1]["group"]), (Some("Ship_B"), &json!("Navy")));
    }

    #[test]
    fn a_script_without_a_rules_list_runs_without_rules() {
        // used to be `expect("rules")`: now an error line and a script with no rules
        let script = crate::rules::Script::new(&json!({"players": []}), json!({}));
        assert!(!script.briefing_opening);
    }
    use super::*;

    /// Mission 5's Waystation Grant has no 'Setup Island' rule. It must still be a rules unit, or docking there never satisfies the
    /// opening 'Group/Unit Docked' condition and the mission cannot advance. Its pirate base has none either.
    #[test]
    #[ignore = "needs imported assets"]
    fn a_base_without_a_setup_rule_is_a_dock_target_of_the_rules() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>();
        app.insert_resource(Library::load(assets_dir())).init_resource::<crate::fx::FxLib>().init_resource::<crate::ship::Fleets>();
        let map: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission05/map.json")).unwrap()).unwrap();
        let objects: Vec<Value> = map["objects"].as_array().unwrap().iter().filter(|o| o["type"] == "Base_Grant" || o["type"] == "Base_Pirate").cloned().collect();
        let bases: Vec<(Entity, Value)> = objects.into_iter().map(|o| (app.world_mut().spawn(Transform::default()).id(), o)).collect();
        let grant = bases.iter().find(|(_, o)| o["type"] == "Base_Grant").unwrap().0;
        let pirate = bases.iter().find(|(_, o)| o["type"] == "Base_Pirate").unwrap().0;
        app.world_mut()
            .run_system_once(move |mut commands: Commands, assets: Res<AssetServer>, lib: Res<Library>, fxl: Res<crate::fx::FxLib>| {
                spawn(&mut commands, &assets, &lib, &fxl, "mission05", &bases, None)
            })
            .unwrap();
        let base = app.world().get::<MissionBase>(grant).expect("Base_Grant is a MissionBase");
        let mission = load_id("mission05");
        let mut player = base.unit(Entity::PLACEHOLDER, &Transform::default(), 0.0, &mission.script.alliances);
        (player.primary, player.owner, player.id) = (true, mission.script.player().into(), -2);
        let mut w = vec![player, base.unit(grant, &Transform::default(), 0.0, &mission.script.alliances)];
        mission.script.tag(&mut w);
        assert!(mission.script.dock_targets(&w).contains(&grant), "the opening dock rule waits for Grant");
        // The pirate base has no setup rule either, and the mission is won by destroying its mission section: it needs its guns and hit points.
        assert!(app.world().get::<crate::combat::ArmedBase>(pirate).is_some() && app.world().get::<crate::combat::Health>(pirate).is_some());
        assert_eq!(app.world().get::<MissionBase>(pirate).unwrap().side, crate::alliance::NEUTRAL, "no owner until 'Set Player Owners & AI'");
    }

    /// Mission 11's pirate asteroids are island objects with guns and hit points (read from the original's data), owned by their own player.
    #[test]
    #[ignore = "needs imported assets"]
    fn mission_11_armed_asteroids_become_armed_bases_owned_by_the_armed_asteroids_player() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>();
        app.insert_resource(Library::load(assets_dir())).init_resource::<crate::fx::FxLib>().init_resource::<crate::ship::Fleets>();
        let map: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission11/map.json")).unwrap()).unwrap();
        let objects: Vec<Value> = map["objects"].as_array().unwrap().iter().filter(|o| o["type"].as_str().is_some_and(|t| t.ends_with("_Armed"))).cloned().collect();
        assert_eq!(objects.len(), 32);
        let bases: Vec<(Entity, Value)> = objects.into_iter().map(|o| (app.world_mut().spawn(Transform::default()).id(), o)).collect();
        let ids: Vec<Entity> = bases.iter().map(|b| b.0).collect();
        app.world_mut()
            .run_system_once(move |mut commands: Commands, assets: Res<AssetServer>, lib: Res<Library>, fxl: Res<crate::fx::FxLib>| {
                spawn(&mut commands, &assets, &lib, &fxl, "mission11", &bases, None)
            })
            .unwrap();
        for e in ids {
            let base = app.world().get::<MissionBase>(e).expect("an armed asteroid is a MissionBase");
            assert_eq!(Some(base.side), load_id("mission11").script.alliances.side_of("Armed Asteroids"));
            assert!(app.world().get::<crate::combat::ArmedBase>(e).is_some() && app.world().get::<crate::combat::Health>(e).is_some());
        }
    }

    /// #939 step 3: every ship carries its world state, with the original's defaults: visible, no invulnerability, no lifeboats until
    /// a rule sets it, the captain's stance (Aggressive) and no script identity. Asset-free.
    #[test]
    fn every_ship_carries_its_world_state_with_the_originals_defaults() {
        let mut world = World::new();
        let e = world.spawn(crate::Ship::new(0, crate::Side::Enemy)).id();
        let m = world.get::<MissionShip>(e).expect("a required component of every ship");
        assert!(m.visible && m.invuln == 0.0 && !m.create_lifeboats && !m.human);
        assert_eq!((m.id, m.name.as_str(), m.stance), (-1, "", rules::Stance::Aggressive));
    }

    /// #939 step 5: only a retail mission played without `--ship` counts toward the campaign total; the run says so, not the script.
    #[test]
    fn only_a_retail_mission_without_a_ship_override_scores() {
        let run = |mission: &str, ship: Option<&str>| CampaignRun { mission: mission.into(), ship: ship.map(String::from) };
        assert!(run("mission04", None).scores());
        assert!(!run("mission04", Some("Ship_Navy_Cutter")).scores(), "a --ship play-test");
        assert!(!run("tutorial", None).scores() && !run("my_custom_mission", None).scores());
    }

    #[test]
    fn victory_points_accumulate_across_missions_without_double_counting() {
        let mut points = CampaignPoints::default();
        points.record_score("mission01", 2);
        points.record_score("mission01", 2);
        points.record_score("mission01", 5);
        points.record_score("mission02", 3);
        assert_eq!(points.total, 8);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn checkpoint_preserves_outfitting_without_refunding_current_mission_spending() {
        let mut p = CampaignPoints { total: 4, mission: "mission03".into(), last_score: 10, ..default() };
        p.outfit.hired.push("Crew_Navy_BenH".into());
        p.outfit.ships.entry("test".into()).or_default().crew[0].push("Crew_Navy_BenH".into());
        let save = p.snapshot("outfit", "mission03");
        assert_eq!((save.points, save.replay_debt), (0, 6));
        assert_eq!(CampaignSave::from_json(&save.to_json()), Some(save.clone()));
        let mut replay = CampaignPoints { total: save.points, replay_debt: save.replay_debt, outfit: save.outfit.clone(), ..default() };
        replay.record_score("mission03", 2);
        let partial = replay.snapshot("partial", "mission03");
        assert_eq!((partial.points, partial.replay_debt), (0, 6));
        assert_eq!(partial.outfit, save.outfit);
        replay.record_score("mission03", 10);
        assert_eq!((replay.total, replay.replay_debt), (4, 0));
        let legacy = serde_json::json!({"name": "old", "mission": "mission03", "points": 29});
        let legacy = CampaignSave::from_json(&legacy).unwrap();
        assert_eq!(legacy.outfit, crate::crew_arms::Outfit::default());
        assert_eq!(legacy.replay_debt, 0);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn shipped_saves_cover_every_mission_and_snapshot_excludes_this_missions_points() {
        let saves = list_saves();
        let shipped: Vec<_> = saves.iter().filter(|s| s.1).map(|s| s.0.mission.as_str()).collect();
        assert_eq!(shipped.len(), 13);
        assert!(shipped.contains(&"mission13"));
        let m5 = saves.iter().find(|s| s.0.mission == "mission05").unwrap();
        assert_eq!((m5.0.points, m5.0.crew.len(), m5.0.arms.len()), (94, 21, 12));
        let p = CampaignPoints { total: 94 + 7, crew: m5.0.crew.clone(), mission: "mission05".into(), last_score: 7, ..default() };
        let snap = p.snapshot("x", "mission05");
        assert_eq!((snap.points, snap.crew.len()), (94, 21), "mission 5's 7 points are not part of its start");
        assert_eq!(CampaignSave::from_json(&snap.to_json()), Some(snap));
        assert_eq!(save_path("../a/b"), user_dir().map(|d| d.join("saves/ab.json")));
        assert_eq!(save_path("//"), None);
    }

    #[test]
    fn user_dir_prefers_appdata_on_windows_but_keeps_an_existing_home_folder() {
        let p = |s: &str| Some(std::path::PathBuf::from(s));
        let (home, appdata) = (p("/h"), p("/a"));
        let old = std::path::PathBuf::from("/h/.local/share/openprocyon");
        let new = std::path::PathBuf::from("/a/openprocyon");
        let none = |_: &std::path::Path| false;
        assert_eq!(user_dir_from(p("/x"), home.clone(), appdata.clone(), true, none), p("/x/openprocyon"));
        assert_eq!(user_dir_from(None, home.clone(), appdata.clone(), true, none), Some(new.clone()));
        assert_eq!(user_dir_from(None, home.clone(), appdata.clone(), true, |d| d == old), Some(old.clone()));
        assert_eq!(user_dir_from(None, home.clone(), appdata.clone(), true, |_| true), Some(new), "both exist: APPDATA");
        assert_eq!(user_dir_from(None, home.clone(), None, true, none), Some(old.clone()));
        assert_eq!(user_dir_from(None, home, appdata, false, none), Some(old), "Linux/macOS: HOME first as before");
        assert_eq!(user_dir_from(None, None, None, true, none), None);
    }

    #[test]
    fn campaign_points_round_trip_to_user_save() {
        let dir = std::env::temp_dir().join(format!("procyon-campaign-test-{}", std::process::id()));
        let path = dir.join("campaign-points.json");
        let points = CampaignPoints { total: 27, ..Default::default() };
        points.save_to(path.clone()).unwrap();
        assert_eq!(CampaignPoints::load_from(path).total, 27);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_or_invalid_mission_file_is_an_error_naming_the_file_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("procyon-load-{}", std::process::id())).join("maps/m1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mission.json"), "{\"rules\": []}").unwrap();
        let err = super::read_mission_files(&dir).unwrap_err();
        assert!(err.contains("media.json"), "{err}");
        std::fs::write(dir.join("media.json"), "not json").unwrap();
        let err = super::read_mission_files(&dir).unwrap_err();
        assert!(err.contains("media.json"), "{err}");
        std::fs::write(dir.join("media.json"), "{}").unwrap();
        std::fs::write(dir.join("mission.json"), "").unwrap();
        assert!(super::read_mission_files(&dir).unwrap_err().contains("mission.json"));
        std::fs::write(dir.join("mission.json"), "{}").unwrap();
        assert!(super::read_mission_files(&dir).is_ok());
        std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn custom_missions_are_listed_per_mod_in_campaign_order_and_chain_within_their_mod() {
        let dir = std::env::temp_dir().join(format!("procyon-custom-missions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        // Saga: a two-mission campaign in mod.json order, plus a retail override and a map with no mission (both left out).
        write("saga/mod.json", r#"{"name": "Saga", "missions": ["b_second", "a_first"]}"#);
        for id in ["a_first", "b_second", "mission03", "tutorial"] {
            write(&format!("saga/maps/{id}/mission.json"), "{}");
        }
        write("saga/maps/skirmish_only/map.json", "{}");
        write("merged/b_second/map.json", r#"{"name": "The Second", "description": "Two."}"#);
        // Lone: no name, one mission.
        write("lone/maps/solo/mission.json", "{}");
        let list = custom_missions_in(&[dir.join("saga"), dir.join("lone")], &dir.join("merged"));
        let rows: Vec<_> = list.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.campaign.as_str())).collect();
        assert_eq!(rows, [("b_second", "The Second", "Saga"), ("a_first", "a_first", "Saga"), ("solo", "solo", "lone")]);
        assert_eq!(list[0].description, "Two.");
        assert_eq!(next_custom(&list, "b_second").as_deref(), Some("a_first"));
        assert_eq!(next_custom(&list, "a_first"), None, "the campaign ends at its mod's last mission");
        assert_eq!(next_custom(&list, "solo"), None);
        assert!(is_campaign("mission03") && !is_campaign("mission_x") && !is_campaign("mission"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Not retail: what a won custom mission hands to the next one of its mod campaign (`OP Set Campaign Counter`).
    #[test]
    fn campaign_values_pass_from_a_won_mission_to_the_next_one_of_the_same_campaign_only() {
        let m = |id: &str, campaign: &str| CustomMission { id: id.into(), name: id.into(), description: String::new(), campaign: campaign.into() };
        let list = [m("one", "Saga"), m("two", "Saga"), m("three", "Saga"), m("other", "Elsewhere")];
        let mut values = CampaignValues::default();
        assert!(values.incoming_in(&list, "one").is_empty(), "the first mission starts with nothing");
        assert!(values.incoming_in(&list, "two").is_empty(), "the first one was not won yet");
        values.commit("one", HashMap::from([("rescued".to_string(), 3.0)]));
        assert_eq!(values.incoming_in(&list, "two").get("rescued"), Some(&3.0), "the next mission starts with what the won one handed on");
        assert_eq!(values.incoming_in(&list, "two").get("rescued"), Some(&3.0), "a replay starts from the same values");
        assert!(values.incoming_in(&list, "three").is_empty(), "only the mission before it hands values on");
        assert!(values.incoming_in(&list, "other").is_empty(), "another campaign does not see them, even when listed next");
        assert!(values.incoming_in(&list, "not listed").is_empty());
        values.commit("one", HashMap::from([("rescued".to_string(), 5.0)]));
        assert_eq!(values.incoming_in(&list, "two").get("rescued"), Some(&5.0), "a mission won again hands on its new values");
    }

    /// Not retail: only a mission a mod adds takes the custom-mission paths (its map's `mines`); a retail id or a tutorial never does,
    /// even when a mod ships a copy of it (`custom_missions_in` leaves those out).
    #[test]
    fn retail_missions_and_tutorials_are_never_custom() {
        let dir = std::env::temp_dir().join(format!("procyon-is-custom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for id in ["harbour", "mission03", "tutorial", "basic_tutorial"] {
            let p = dir.join(format!("saga/maps/{id}/mission.json"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "{}").unwrap();
        }
        let list = custom_missions_in(&[dir.join("saga")], &dir.join("merged"));
        assert!(is_custom_in(&list, "harbour"));
        for retail in ["mission03", "mission01", "tutorial", "basic_tutorial", "red_rover"] {
            assert!(!is_custom_in(&list, retail), "{retail}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
