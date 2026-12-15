//! The mission-authoring command line flags that run without starting a battle (`docs/modding.md`, "Authoring missions"):
//! `--dump-rule-schema [path]` and `--check-mission <map id | all>`; and `--rule-trace` / `--why "<rule>"`, which only configure the
//! interpreter's trace for the battle that follows; and `--rule-report <file>`, which names the file the battle's rule report goes to.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::check::{Finding, Level, Problem, check_with};
use super::{TraceOptions, schema, set_trace};

/// `--dump-rule-schema [path]`: writes the rule schema as JSON to `path` (stdout without one) and returns the exit status; `None`
/// when the flag is not given. Needs no game assets.
pub fn dump_schema(args: &[String]) -> Option<i32> {
    let i = args.iter().position(|a| a == "--dump-rule-schema")?;
    let json = serde_json::to_string_pretty(&crate::authoring::rule_schema()).expect("schema is JSON");
    match args.get(i + 1).filter(|a| !a.starts_with("--")) {
        Some(path) => match std::fs::write(path, json + "\n") {
            Ok(()) => {
                eprintln!("wrote {} rule Types to {path}", schema::RULE_TYPES.len());
                Some(0)
            }
            Err(e) => {
                eprintln!("cannot write {path}: {e}");
                Some(2)
            }
        },
        None => {
            // A closed pipe (`| head`) is not an error.
            let _ = writeln!(std::io::stdout(), "{json}");
            Some(0)
        }
    }
}

/// Reads the trace flags, then runs `--check-mission` if asked (returning the exit status). Call once the `--mod` overlay is set, so
/// a mod's missions are found like in a normal launch.
pub fn apply(args: &[String]) -> Option<i32> {
    match super::report_path_arg(args) {
        Ok(path) => path.into_iter().for_each(super::set_report_path),
        Err(message) => {
            eprintln!("{message}");
            return Some(2);
        }
    }
    set_trace(TraceOptions { all: args.iter().any(|a| a == "--rule-trace"), why: args.windows(2).filter(|w| w[0] == "--why").map(|w| w[1].clone()).collect() });
    let id = args.iter().position(|a| a == "--check-mission").map(|i| args.get(i + 1).filter(|a| !a.starts_with("--")))?;
    let Some(id) = id else {
        eprintln!("--check-mission takes a map id (the folder under maps/), or `all`");
        return Some(2);
    };
    let maps = crate::assets_dir().join("maps");
    let ids: Vec<String> = if id == "all" { all_ids(&maps) } else { vec![id.clone()] };
    let (mut errors, mut warnings) = (0, 0);
    for id in &ids {
        match check_map(&maps.join(id)) {
            Ok(problems) => {
                let out = &mut std::io::stdout();
                let file = rules_file(&maps.join(id)).and_then(|f| f.file_name()?.to_str().map(String::from)).unwrap_or_default();
                for p in &problems {
                    let _ = writeln!(out, "{id}/{file}: {p}");
                }
                let e = problems.iter().filter(|p| p.level == Level::Error).count();
                let _ = writeln!(out, "{id}: {e} errors, {} warnings", problems.len() - e);
                errors += e;
                warnings += problems.len() - e;
            }
            Err(message) => {
                eprintln!("{id}: {message}");
                return Some(2);
            }
        }
    }
    if ids.len() > 1 {
        println!("{} maps: {errors} errors, {warnings} warnings", ids.len());
    }
    Some(i32::from(errors > 0))
}

/// `check_map` for the log: one line per finding, prefixed with the file as `--check-mission` prints it, and a count line. A folder
/// that cannot be checked at all is one error line.
pub fn report_lines(id: &str, dir: &Path) -> Vec<String> {
    let file = rules_file(dir).and_then(|f| f.file_name()?.to_str().map(String::from)).unwrap_or_else(|| "mission.json".into());
    match check_map(dir) {
        Ok(problems) => {
            let errors = problems.iter().filter(|p| p.level == Level::Error).count();
            let mut lines: Vec<String> = problems.iter().map(|p| format!("{id}/{file}: {p}")).collect();
            lines.push(format!("{id}: {errors} errors, {} warnings", problems.len() - errors));
            lines
        }
        Err(message) => vec![format!("{id}: ERROR: {message}")],
    }
}

/// Every folder under `maps/` with rules (a campaign mission or a skirmish script), sorted.
fn all_ids(maps: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(maps)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| ["mission.json", "script.json"].iter().any(|f| e.path().join(f).is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    ids.sort();
    ids
}

/// A map folder's rules file: `mission.json`, or a skirmish map's `script.json`.
pub fn rules_file(dir: &Path) -> Option<PathBuf> {
    ["mission.json", "script.json"].iter().map(|f| dir.join(f)).find(|p| p.is_file())
}

/// Loads `map.json`, `mission.json` (or a skirmish map's `script.json`) and `media.json` of a map folder and checks its rules, looking
/// up ships and sounds in the game's own asset folder.
pub fn check_map(dir: &Path) -> Result<Vec<Problem>, String> {
    static GAME: std::sync::OnceLock<MissionLookups> = std::sync::OnceLock::new();
    let look = GAME.get_or_init(|| MissionLookups { root: crate::assets_dir().to_path_buf(), sounds: Some(crate::audio::sound_index().keys().cloned().collect()) });
    check_map_docs(dir, Some((&look.root, &|f: &str| look.has_sound(f)))).map(|(problems, _)| problems)
}

/// What `--check-mission` looks up besides the rules, in an asset tree `root`: ship classes (`ships/<id>/ship.json`, only when `root`
/// has a `ships/` folder), sounds (found as the game finds them, `audio::sound`: by name in the sound index, else at
/// `sound/<name>.ogg`; only when `root` has a `sound/` folder) and pictures in the map's own folder (`maps/<id>/`). Making one scans
/// the sounds (over a thousand in a retail import): keep it while the tree does not change.
pub struct MissionLookups {
    root: PathBuf,
    /// The sound index's names (lower case); `None` without imported assets, then ships and sounds are not looked up.
    sounds: Option<std::collections::HashSet<String>>,
}

impl MissionLookups {
    /// Lookups in `root`. `imported` false: the tree has no imported assets (a mod's folder alone), so ships and sounds are not
    /// looked up (anything named would be missing), only pictures, as `--check-mod` does without an import.
    pub fn new(root: &Path, imported: bool) -> MissionLookups {
        let sounds = imported.then(|| crate::data::AssetIndex::scan_sounds(root).into_keys().collect());
        MissionLookups { root: root.to_path_buf(), sounds }
    }

    fn has_sound(&self, name: &str) -> bool {
        self.sounds.as_ref().is_some_and(|s| has_sound(&self.root, s, name))
    }
}

/// Whether the sound `name` is found in the asset tree `root` whose sound index has the names `index` (lower case), as the game finds
/// it (`audio::sound`): by name in the index, else at `sound/<name>.ogg`.
pub(crate) fn has_sound(root: &Path, index: &std::collections::HashSet<String>, name: &str) -> bool {
    let name = name.to_lowercase();
    index.contains(&name) || root.join(format!("sound/{name}.ogg")).is_file()
}

/// [`check_map`] of the documents of map `id` held in memory (an editor's unsaved ones) instead of read from `maps/<id>/`, with the
/// lookups of `look`; a ship class in `also_ships` (exact case, as the loader matches a class id) exists too (one not saved yet).
/// `map` or `media` `Value::Null` is a missing file (a file holding the JSON `null` is the one case the file check differs on).
pub fn check_mission_in(look: &MissionLookups, id: &str, mission: &Value, map: &Value, media: &Value, skirmish: bool, also_ships: &[String]) -> Vec<Finding> {
    let sound = |f: &str| look.has_sound(f);
    let ship = |c: &str| also_ships.iter().any(|s| s == c);
    let lookups = look.sounds.is_some().then_some(Look { root: &look.root, sound: &sound, also_ship: &ship });
    let rules_name = if skirmish { "script.json" } else { "mission.json" };
    let (map, media) = (Some(map).filter(|m| !m.is_null()), Some(media).filter(|m| !m.is_null()));
    check_docs(&look.root.join("maps").join(id), id, rules_name, mission, map, media, lookups)
}

/// `check_map` for a tool that has its own asset tree: `lookups` is the folder ships are looked up in (`ships/<id>/ship.json`, only
/// when it has a `ships/` folder) and the test for a sound by name; `None` skips ship and sound lookups (no assets to look in).
pub fn check_map_in(dir: &Path, lookups: Option<(&Path, &dyn Fn(&str) -> bool)>) -> Result<Vec<Problem>, String> {
    check_map_docs(dir, lookups).map(|(problems, _)| problems)
}

/// The files of a map folder `check_map_in` parsed, for a caller that checks more of the same documents without reading them again.
pub struct MapDocs {
    /// File name of the rules (`mission.json` or `script.json`).
    pub rules_name: String,
    pub mission: Value,
    /// `map.json`, when it is there and valid JSON.
    pub map: Option<Value>,
}

/// `check_map_in` that also hands back the documents it parsed.
pub fn check_map_docs(dir: &Path, lookups: Option<(&Path, &dyn Fn(&str) -> bool)>) -> Result<(Vec<Problem>, MapDocs), String> {
    let rules_file = rules_file(dir).ok_or_else(|| format!("no mission.json or script.json in {}", dir.display()))?;
    let mission = crate::data::try_json(&rules_file).ok_or_else(|| format!("{} is not valid JSON", rules_file.display()))?;
    let (map, media) = (crate::data::try_json(&dir.join("map.json")), crate::data::try_json(&dir.join("media.json")));
    let (id, rules_name) =
        (dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), rules_file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
    let none = |_: &str| false;
    let look = lookups.map(|(root, sound)| Look { root, sound, also_ship: &none });
    let problems = check_docs(dir, &id, &rules_name, &mission, map.as_ref(), media.as_ref(), look);
    Ok((problems, MapDocs { rules_name, mission, map }))
}

/// Where [`check_docs`] looks ships and sounds up: the asset tree, the test for a sound by name, and ship classes that exist without a
/// `ships/<id>/ship.json` there.
struct Look<'a> {
    root: &'a Path,
    sound: &'a dyn Fn(&str) -> bool,
    also_ship: &'a dyn Fn(&str) -> bool,
}

/// The one mission check behind `--check-mission`, `--check-mod` and [`check_mission_in`]: the rules of map `id` (its rules file
/// `rules_name`, `map.json` and `media.json`, `None` when missing) and what they name, pictures looked up in `dir` (`maps/<id>/`).
fn check_docs(dir: &Path, id: &str, rules_name: &str, mission: &Value, map: Option<&Value>, media: Option<&Value>, lookups: Option<Look>) -> Vec<Problem> {
    let skirmish = rules_name == "script.json";
    let (map_v, media_v) = (map.unwrap_or(&Value::Null), media.unwrap_or(&Value::Null));
    let mut problems = check_with(mission, map_v, media_v, skirmish);
    let note = |level, field: &str, message: &str| Problem::new(level, "(mission)", "files", field, message).with_file(&format!("{id}/{field}"));
    // What the mission points at: skipped without imported assets, since there is nothing to look in.
    let picture = |f: &str| dir.join(f).is_file();
    // The loader's class ids, matched exactly: a `type` that differs only in case drops the ship on every platform, though a
    // case-insensitive file system would open its `ship.json`. Scanned once, and only when the mission names a ship.
    let classes = std::cell::OnceCell::<std::collections::HashSet<String>>::new();
    let ship = |c: &str| lookups.as_ref().is_some_and(|l| (l.also_ship)(c) || classes.get_or_init(|| crate::data::ship_ids(l.root).into_iter().collect()).contains(c));
    let sound = |f: &str| lookups.as_ref().is_some_and(|l| (l.sound)(f));
    let (ships_dir, sound_dir) = lookups.as_ref().map_or((false, false), |l| (l.root.join("ships").is_dir(), l.root.join("sound").is_dir()));
    let look =
        super::refs::Lookups { ship: ships_dir.then_some(&ship as &dyn Fn(&str) -> bool), sound: sound_dir.then_some(&sound as &dyn Fn(&str) -> bool), picture: Some(&picture) };
    problems.extend(super::refs::check_references(mission, map_v, media_v, &look));
    for p in &mut problems {
        p.file = format!("{id}/{}", if p.field == "backdrop" { "map.json" } else { rules_name });
    }
    if media.is_none() && !skirmish {
        problems.insert(0, note(Level::Warning, "media.json", "missing: speech events, end messages and ship names are not checked"));
    }
    if map.is_none() {
        problems.insert(0, note(Level::Error, "map.json", "missing or not valid JSON; the map cannot be played"));
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_map_folder_is_checked_with_its_files() {
        let dir = std::env::temp_dir().join(format!("procyon-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rules = json!({"players": [], "rules": [{"name": "R", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "Nonsense"}]}]});
        std::fs::write(dir.join("mission.json"), rules.to_string()).unwrap();
        let lines: Vec<String> = check_map(&dir).unwrap().iter().map(ToString::to_string).collect();
        assert!(lines.iter().any(|l| l.starts_with("ERROR: rule \"R\": action #1 'Nonsense', field \"Type\": unknown action Type")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("map.json") && l.starts_with("ERROR")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("media.json") && l.starts_with("warning")), "{lines:?}");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(check_map(&dir).is_err());
    }

    #[test]
    fn a_missing_backdrop_picture_is_an_error_in_the_map_check() {
        let dir = std::env::temp_dir().join(format!("procyon-backdrop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mission.json"), json!({"players": [], "rules": []}).to_string()).unwrap();
        std::fs::write(dir.join("map.json"), json!({"backdrop": true}).to_string()).unwrap();
        let lines: Vec<String> = check_map(&dir).unwrap().iter().map(ToString::to_string).collect();
        assert!(lines.iter().any(|l| l.starts_with("ERROR") && l.contains("field \"backdrop\"") && l.contains("backdrop.png")), "{lines:?}");
        std::fs::write(dir.join("backdrop.png"), b"x").unwrap();
        let lines: Vec<String> = check_map(&dir).unwrap().iter().map(ToString::to_string).collect();
        assert!(!lines.iter().any(|l| l.contains("backdrop.png")), "{lines:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Retail passes `--check-mission`: its own oddities are warnings, and every Type it uses is in the schema.
    #[test]
    #[ignore = "needs imported assets"]
    fn every_retail_map_checks_without_errors() {
        let maps = crate::assets_dir().join("maps");
        let ids = all_ids(&maps);
        assert!(ids.len() >= 29, "{ids:?}");
        for id in ids {
            let errors: Vec<String> = check_map(&maps.join(&id)).unwrap().iter().filter(|p| p.level == Level::Error).map(ToString::to_string).collect();
            assert!(errors.is_empty(), "{id}: {errors:#?}");
        }
    }

    /// `check_mission_in` over documents in memory gives what the file check gives once they are saved, not what is on disk now.
    #[test]
    fn documents_in_memory_are_checked_like_the_saved_files() {
        let root = std::env::temp_dir().join(format!("procyon-docs-{}", std::process::id()));
        let dir = root.join("maps/m");
        for d in [dir.clone(), root.join("ships/sloop"), root.join("sound/voice")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(root.join("ships/sloop/ship.json"), "{}").unwrap();
        std::fs::write(root.join("sound/voice/hail.ogg"), b"x").unwrap();
        let play = |file: &str| json!({"Type": "Play Music Track", "File Name": file});
        let on_disk = json!({"players": [], "ships": [{"type": "sloop"}], "rules": [{"name": "R", "conditions": [{"Type": "World Initialize"}], "actions": [play("hail")]}]});
        let edited = json!({"players": [], "ships": [{"type": "sloop"}, {"type": "frigate"}, {"type": "brig"}],
            "rules": [{"name": "R", "conditions": [{"Type": "World Initialize"}], "actions": [play("hail"), play("gone"), {"Type": "Nonsense"}]}]});
        let map = json!({"backdrop": true});
        std::fs::write(dir.join("mission.json"), on_disk.to_string()).unwrap();
        std::fs::write(dir.join("map.json"), map.to_string()).unwrap();
        let look = MissionLookups::new(&root, true);
        let lines = |p: Vec<Problem>| p.iter().map(|p| format!("{}: {p}", p.file)).collect::<Vec<_>>();
        let saved = |m: &Value| {
            std::fs::write(dir.join("mission.json"), m.to_string()).unwrap();
            lines(check_map_docs(&dir, Some((&root, &|f: &str| look.has_sound(f)))).unwrap().0)
        };
        let in_memory = lines(check_mission_in(&look, "m", &edited, &map, &Value::Null, false, &["brig".into()]));
        let all = lines(check_mission_in(&look, "m", &edited, &map, &Value::Null, false, &[]));
        assert_ne!(all, saved(&on_disk), "the documents in memory are checked, not the files");
        assert_eq!(all, saved(&edited));
        for hit in ["'Nonsense'", "'frigate'", "gone", "backdrop.png", "media.json"] {
            assert!(in_memory.iter().any(|l| l.contains(hit)), "{hit}: {in_memory:#?}");
        }
        assert!(!in_memory.iter().any(|l| l.contains("'brig'") || l.contains("'sloop'") || l.contains("'hail")), "{in_memory:#?}");
        assert!(all.iter().any(|l| l.contains("'brig'")), "a class not saved yet exists only when named: {all:#?}");
        assert!(
            lines(check_mission_in(&MissionLookups::new(&root, false), "m", &edited, &map, &Value::Null, false, &[])).iter().all(|l| !l.contains("frigate") && !l.contains("gone"))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A ship `type` is matched against the loader's class ids by exact case, on every platform: `Sloop` for the class `sloop` is an
    /// error even where the file system would open `ships/Sloop/ship.json` (Windows, macOS).
    #[test]
    fn a_ship_class_differing_only_in_case_is_flagged() {
        let root = std::env::temp_dir().join(format!("procyon-case-{}", std::process::id()));
        let dir = root.join("maps/m");
        for d in [dir.clone(), root.join("ships/sloop"), root.join("sound")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(root.join("ships/sloop/ship.json"), "{}").unwrap();
        let mission = json!({"players": [], "ships": [{"type": "sloop"}, {"type": "Sloop"}], "rules": []});
        std::fs::write(dir.join("mission.json"), mission.to_string()).unwrap();
        std::fs::write(dir.join("map.json"), "{}").unwrap();
        let types = |p: Vec<Problem>| p.into_iter().filter(|p| p.field == "type").map(|p| p.to_string()).collect::<Vec<_>>();
        let look = MissionLookups::new(&root, true);
        let in_memory = types(check_mission_in(&look, "m", &mission, &json!({}), &Value::Null, false, &[]));
        let on_disk = types(check_map_docs(&dir, Some((&root, &|_: &str| false))).unwrap().0);
        for found in [&in_memory, &on_disk] {
            assert!(found.len() == 1 && found[0].contains("'Sloop'"), "{found:#?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// On every retail map the in-memory check gives exactly what `--check-mission` gives for the files.
    #[test]
    #[ignore = "needs imported assets"]
    fn the_in_memory_check_agrees_with_check_mission_on_retail() {
        let maps = crate::assets_dir().join("maps");
        let look = MissionLookups::new(crate::assets_dir(), true);
        let lines = |p: Vec<Problem>| p.iter().map(|p| format!("{}: {p}", p.file)).collect::<Vec<_>>();
        for id in all_ids(&maps) {
            let dir = maps.join(&id);
            let rules = rules_file(&dir).unwrap();
            let read = |f: &Path| crate::data::try_json(f).unwrap_or(Value::Null);
            let skirmish = rules.ends_with("script.json");
            let found = check_mission_in(&look, &id, &read(&rules), &read(&dir.join("map.json")), &read(&dir.join("media.json")), skirmish, &[]);
            assert_eq!(lines(found), lines(check_map(&dir).unwrap()), "{id}");
        }
    }

    #[test]
    fn the_schema_dump_needs_no_assets() {
        assert_eq!(dump_schema(&["game".into()]), None);
        let path = std::env::temp_dir().join(format!("procyon-schema-{}.json", std::process::id()));
        let args = ["game".to_string(), "--dump-rule-schema".into(), path.to_string_lossy().into_owned()];
        assert_eq!(dump_schema(&args), Some(0));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(v["types"].as_array().is_some_and(|t| t.iter().any(|t| t["name"] == "Group Destroyed" && t["role"] == "condition")));
    }
}
