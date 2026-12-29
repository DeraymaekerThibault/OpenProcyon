//! `--check-mod <dir>`: everything that can be said about a mod folder without starting a game, as a list of [`Finding`]s.
//!
//! The mod is laid over the imported assets (and the mods it `requires`, when installed) in a temporary overlay, exactly as the game
//! does, and then looked at from three sides: what the loader refuses (skipped files, `mod.json`), what the author wrote that nothing
//! reads (unknown keys, from the same schemas the editor gets, `authoring::schemas`), and what the files name that is not there
//! (layers, hardpoints, guns, bullets, effects, sounds, scenery models). Missions go through the mission checker (`--check-mission`)
//! with a few extra warnings. Without imported assets only what the mod's own files can show is checked.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

use crate::data::derive;
use crate::modding::{self, Installed};
use crate::rules::check::{Finding, JsonPath, Level, did_you_mean, duplicate_ids, missing_scenery, nearest, nebula_agreement, outside_world, unused_definitions};

/// The layout version of `--check-mod --json` (its `version` field): the top-level keys and the fields of [`Finding`]. Raised when a
/// field is renamed or removed or changes meaning; a new field keeps it. A tool refuses a version it does not know
/// (OpenProcyon-editor#28: tool outputs are versioned, not frozen).
pub const CHECK_MOD_VERSION: u32 = 1;

/// Checks the mod in `dir` against the imported assets in `base` (`None`: nothing imported, so only the mod's own files are looked
/// at and one warning says what was skipped). The mods `dir` lists in `requires` are laid under it when they are installed. Writes
/// nothing but a scratch folder under the system's temp folder, which it removes; starts no window. Findings come in the order the
/// checks run: `mod.json`, files the loader skipped, keys, ships, weapons, missions.
pub fn check_mod(dir: &Path, base: Option<&Path>) -> Vec<Finding> {
    check_mod_with(dir, base, &modding::installed(crate::bundled_mods_dir().as_deref()))
}

/// `check_mod` with the installed mods given (the `requires` of the mod are looked up among them).
pub(super) fn check_mod_with(dir: &Path, base: Option<&Path>, installed: &[Installed]) -> Vec<Finding> {
    check(dir, base, installed, None)
}

/// `check_mod` that builds its overlay in `scratch`, a folder the caller owns and keeps (missing, empty, or used by an earlier
/// `check_mod_in`), instead of a new one it removes. Checking again builds much faster: the overlay of the earlier check is reused
/// (`authoring::overlay_into`). For a tool that checks a mod again after each edit (the editor); checks into one folder run one at a time.
pub fn check_mod_in(dir: &Path, base: Option<&Path>, scratch: &Path) -> Vec<Finding> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    check(dir, base, &modding::installed(crate::bundled_mods_dir().as_deref()), Some(scratch))
}

fn check(dir: &Path, base: Option<&Path>, installed: &[Installed], kept: Option<&Path>) -> Vec<Finding> {
    // A folder with no `ships/` is not an import (an empty user folder): treat it as no assets.
    let base = base.filter(|b| b.join("ships").is_dir());
    let mut c =
        Checker { dir, root: PathBuf::new(), base: base.map(Path::to_path_buf), have_base: base.is_some(), out: vec![], unchecked: 0, deps: vec![], spellings: Default::default() };
    if !dir.is_dir() {
        c.error("", "", format!("{} is not a folder", dir.display()));
        return c.out;
    }
    let meta = std::fs::read(dir.join("mod.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let deps = c.mod_json(meta.as_ref(), installed);
    c.deps.clone_from(&deps);
    // The overlay: the base (or an empty folder), the required mods, the mod.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let scratch = kept.map_or_else(|| std::env::temp_dir().join(format!("procyon-check-mod-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))), Path::to_path_buf);
    if kept.is_none() {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    let (empty, root) = (scratch.join("base"), scratch.join("overlay"));
    if std::fs::create_dir_all(&empty).is_err() {
        c.error("", "", format!("cannot create a scratch folder in {}", scratch.display()));
        return c.out;
    }
    let layers: Vec<PathBuf> = deps.iter().cloned().chain([dir.to_path_buf()]).collect();
    match modding::overlay_into(base.unwrap_or(&empty), &layers, &root) {
        Ok(report) => {
            c.root = root;
            if let Some(entry) = report.mods.last() {
                // The HUD layout's base and edits are checked with their places in the file (`hud_layout`), against `content/` too,
                // which this overlay has not: its "extends unknown" and edit warnings would be wrong or repeated. Any other reason the
                // overlay skipped the layout (it does not parse) is the game's too.
                let layout = |file: &str| file == crate::hud_layout::PATH;
                let shown = |(f, why): &&(String, String)| !(layout(f) && why.starts_with("extends unknown '"));
                for (file, why) in entry.skipped.iter().filter(shown) {
                    // Without the game's files a mod that extends a retail file cannot be merged: not the mod's fault.
                    if !c.have_base && why.starts_with("extends unknown '") {
                        c.unchecked += 1;
                    } else {
                        let why = c.tidy(why);
                        let ptr = merge_pointer(&why);
                        c.error(file, ptr, why);
                    }
                }
                for (file, why) in entry.warnings.iter().filter(|(f, _)| !layout(f)) {
                    let why = c.tidy(why);
                    let ptr = merge_pointer(&why);
                    c.warn(file, ptr, why);
                }
                for file in &entry.unused_textures {
                    c.warn(file, "", "no model uses this texture override; check the name".into());
                }
            }
            c.run();
        }
        Err(e) => c.error("", "", e),
    }
    if kept.is_none() {
        modding::forget_overlay(&scratch.join("overlay"));
        let _ = std::fs::remove_dir_all(&scratch);
    }
    if !c.have_base {
        let files = if c.unchecked > 0 { format!(", and {} file(s) that extend a retail file", c.unchecked) } else { String::new() };
        c.out.push(Finding::in_file(
            Level::Warning,
            "",
            "",
            format!("no imported assets found: ships, models, weapons, effects and sounds the mod does not bring itself were not looked up{files}; import the game (make assets) for the full check"),
        ));
    }
    c.out
}

/// The place a keyed-merge message names (`merges '/objects': ...`, docs/modding.md "Changing one entry of a list"), else the
/// whole file. The message holds a JSON pointer; its `~1` / `~0` escapes are undone so the finding's `pointer` is that pointer.
fn merge_pointer(why: &str) -> JsonPath {
    let ptr = why.strip_prefix("merges '").and_then(|r| r.split_once("':")).map_or("", |(ptr, _)| ptr);
    ptr.split('/').skip(1).fold(JsonPath::default(), |path, seg| path.key(seg.replace("~1", "/").replace("~0", "~")))
}

struct Checker<'a> {
    dir: &'a Path,
    /// The overlay folder (base + mods); empty until built.
    root: PathBuf,
    /// The imported assets, when there are any.
    base: Option<PathBuf>,
    have_base: bool,
    out: Vec<Finding>,
    /// Files that could not be merged without the game's own files.
    unchecked: usize,
    /// The mods this one `requires`, in overlay order.
    deps: Vec<PathBuf>,
    /// The folders `tidy` takes out of messages ([`folder_spellings`] of the overlay and the mod), made at the first message.
    spellings: std::cell::OnceCell<Vec<String>>,
}

/// Every way a message may spell the folders `folders`, longest first, each ending with the platform's separator (`join("")`, the
/// one a joined path has after it): as given, resolved, and resolved without Windows' verbatim prefix (`\\?\C:\x` is `C:\x`,
/// `\\?\UNC\server\share` is `\\server\share`). The overlay names its files by the resolved path, and on Windows that differs from
/// the given one by the prefix and by long names (`C:\Users\RUNNER~1` resolves to `C:\Users\runneradmin`).
fn folder_spellings(folders: &[&Path]) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for folder in folders {
        let resolved = std::fs::canonicalize(folder).ok();
        let plain = resolved.as_ref().and_then(|r| plain_windows_path(r.to_str()?)).map(PathBuf::from);
        let spelled = [Some(folder.to_path_buf()), resolved, plain];
        all.extend(spelled.into_iter().flatten().filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("").display().to_string()));
    }
    all.sort_by_key(|s| std::cmp::Reverse(s.len()));
    all.dedup();
    all
}

/// A resolved Windows path without its verbatim prefix: `\\?\UNC\server\share` as `\\server\share`, `\\?\C:\x` as `C:\x`; `None` for
/// a path without the prefix.
fn plain_windows_path(path: &str) -> Option<String> {
    path.strip_prefix(r"\\?\UNC\").map(|rest| format!(r"\\{rest}")).or_else(|| path.strip_prefix(r"\\?\").map(str::to_string))
}

impl Checker<'_> {
    fn error(&mut self, file: &str, path: impl Into<JsonPath>, message: String) {
        self.out.push(Finding::in_file(Level::Error, file, path, message));
    }
    fn warn(&mut self, file: &str, path: impl Into<JsonPath>, message: String) {
        self.out.push(Finding::in_file(Level::Warning, file, path, message));
    }
    /// A finding with a "did you mean" tail and the suggestion as data.
    fn with_hint(&mut self, level: Level, file: &str, path: impl Into<JsonPath>, message: String, suggestion: Option<&str>) {
        let mut f = Finding::in_file(level, file, path, format!("{message}{}", did_you_mean(suggestion)));
        f.suggestion = suggestion.map(String::from);
        self.out.push(f);
    }

    /// `mod.json`: value types, `game_version` against this engine, `format`, `requires` and `missions`. Returns the folders of the
    /// installed mods `requires` names (what they require first), to be laid under this one.
    fn mod_json(&mut self, meta: Option<&Value>, installed: &[Installed]) -> Vec<PathBuf> {
        let file = "mod.json";
        if !self.dir.join(file).is_file() {
            self.warn(file, "", "no mod.json: the mod's id is its folder name and the Mods screen has no name or description for it".into());
            return vec![];
        }
        // A file that does not parse is reported with the files the overlay skipped (`check`).
        let Some(meta) = meta.and_then(Value::as_object) else { return vec![] };
        for key in ["id", "name", "version", "description", "category", "game_version"] {
            if meta.get(key).is_some_and(|v| !v.is_string()) {
                self.error(file, key, format!("{} is not a string; the game ignores it", meta[key]));
            }
        }
        if meta.get("default").is_some_and(|v| !v.is_boolean()) {
            self.error(file, "default", format!("{} is not true or false; the game ignores it", meta["default"]));
        }
        match meta.get("format") {
            Some(v) if v.as_u64().is_none_or(|n| n > u64::from(u32::MAX)) => self.error(file, "format", format!("{v} is not a whole number; the game ignores it")),
            Some(v) if v.as_u64().is_some_and(|n| n > u64::from(modding::MOD_FORMAT)) => {
                self.warn(file, "format", format!("mod format {v}; this engine reads format {}, so some of it may be ignored", modding::MOD_FORMAT));
            }
            _ => {}
        }
        if let Some(text) = meta.get("game_version").and_then(Value::as_str) {
            match (modding::parse_version(text), modding::parse_version(crate::authoring::ENGINE_VERSION)) {
                (None, _) => self.error(file, "game_version", format!("{text:?} is not a version like \"0.2.0\"; the game ignores it")),
                (Some(want), Some(have)) if want > have => {
                    self.warn(file, "game_version", format!("the mod asks for OpenProcyon {text} or newer; this is {}, so it may not work", crate::authoring::ENGINE_VERSION));
                }
                _ => {}
            }
        }
        let list = |key: &str| -> Option<Vec<String>> {
            let items = meta.get(key)?.as_array()?;
            let strings: Vec<String> = items.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            (strings.len() == items.len()).then_some(strings)
        };
        for key in ["missions", "requires"] {
            if meta.get(key).is_some() && list(key).is_none() {
                self.error(file, key, format!("{} is not a list of strings; the game ignores it", meta[key]));
            }
        }
        for id in list("missions").unwrap_or_default() {
            if !self.dir.join("maps").join(&id).join("mission.json").is_file() {
                self.warn(file, "missions", format!("'{id}' has no maps/{id}/mission.json in this mod"));
            }
        }
        // `requires`, and what those require, laid under this mod when installed: every mod after all the mods it requires (a
        // post-order walk), whatever order the ids are listed in.
        let own_id = meta.get("id").and_then(Value::as_str).map(String::from).or_else(|| self.dir.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
        fn visit<'m>(id: &str, installed: &'m [Installed], seen: &mut HashSet<String>, order: &mut Vec<&'m Installed>, missing: &mut Vec<String>) {
            if !seen.insert(id.to_string()) {
                return;
            }
            match installed.iter().find(|m| m.id == id) {
                Some(m) => {
                    for need in &m.requires {
                        visit(need, installed, seen, order, missing);
                    }
                    order.push(m);
                }
                None => missing.push(id.to_string()),
            }
        }
        let (mut seen, mut order, mut missing) = (HashSet::from([own_id]), vec![], vec![]);
        for id in list("requires").unwrap_or_default() {
            visit(&id, installed, &mut seen, &mut order, &mut missing);
        }
        for id in missing {
            self.warn(file, "requires", format!("requires mod {id:?}, which is not installed; its files are not part of this check"));
        }
        let own = std::fs::canonicalize(self.dir).ok();
        let deps: Vec<PathBuf> = order.iter().map(|m| m.dir.clone()).filter(|d| std::fs::canonicalize(d).ok() != own).collect();
        deps
    }

    fn run(&mut self) {
        let mut files = vec![];
        // Links are not mod files: the overlay reports them as skipped.
        modding::walk_mod(self.dir, Path::new(""), &mut files, &mut vec![]);
        files.sort();
        let rel = |p: &PathBuf| p.to_string_lossy().replace('\\', "/");
        let schemas = crate::authoring::schemas();
        for f in &files {
            let name = rel(f);
            let Some(schema) = schema_of(&name).and_then(|s| schemas.iter().find(|(n, _)| *n == s)).map(|(_, s)| s) else { continue };
            let Some(mut doc) = crate::data::try_json(&self.dir.join(f)).filter(Value::is_object) else { continue };
            if doc.get("extends").is_some() {
                // The overlay takes the `$remove` markers out of the lists it merges by key: not unknown keys there.
                for ptr in modding::keyed_pointers(&doc, &name) {
                    for entry in doc.pointer_mut(&ptr).and_then(Value::as_array_mut).into_iter().flatten() {
                        entry.as_object_mut().map(|o| o.remove("$remove"));
                    }
                }
            }
            if !name.starts_with("ships/")
                && let Some(o) = doc.as_object_mut()
            {
                // Merge keywords of any file extended over a sibling.
                o.remove("extends");
                o.remove("set");
                if o.get("merge").is_some_and(Value::is_object) {
                    o.remove("merge");
                }
            }
            if name.starts_with("maps/")
                && let Some(v) = doc.as_object_mut().and_then(|o| o.remove("format"))
            {
                // Format 1: one version per mod (OpenProcyon-editor#28). The file still loads; the key means nothing.
                let message = format!("`format` {v} here is not read: a mod has one version, `format` in mod.json; remove this key");
                self.warn(&name, "format", message);
            }
            self.out.extend(unknown_key_findings(schema, &doc, &name));
            if schema_of(&name) == Some("map.schema.json") {
                // The loader reads a value of the wrong type as absent (`"objects": "oops"` is an empty list): say so, naming file and field.
                let mut wrong = vec![];
                crate::data::shape_problems(schema, schema, &doc, "", &mut wrong);
                for (at, why) in wrong {
                    self.error(&name, json_path(&at), format!("{why}; the game reads a value of the wrong type as missing"));
                }
            }
        }
        if self.have_base {
            self.references(&files);
        }
        let reported = self.weapons();
        self.ships(&files, reported);
        self.scenery_lights();
        self.missions();
        self.skirmish_maps();
        self.hud_layout(&files);
    }

    /// `data/hud/layout.json` (docs/hud-layout.md), when the mod brings one: keys nothing reads, and names the game does not know
    /// (widget types, anchors, styles, bindings and where they may be used, actions, colours); with imported assets, also the
    /// pictures and fonts it names that neither the overlay nor the engine's `content/` has.
    fn hud_layout(&mut self, files: &[PathBuf]) {
        let file = crate::hud_layout::PATH;
        if !files.iter().any(|f| f.to_string_lossy().replace('\\', "/") == file) {
            return;
        }
        // A file that does not parse is reported with the files the overlay skipped (`check`).
        let Some(doc) = crate::data::try_json(&self.dir.join(file)) else { return };
        // A layout with `extends` is laid over the one below it, as in the game: the required mods (the last one first), the
        // engine's `content/`, the imported assets.
        let layers: Vec<PathBuf> = std::iter::once(self.dir.to_path_buf()).chain(self.deps.iter().rev().cloned()).chain([crate::content_dir()]).chain(self.base.clone()).collect();
        let read = |i: usize, name: &str| crate::data::try_json(&layers[i].join(format!("data/hud/{name}.json")));
        let base = |name: &str| {
            let from = usize::from(name == "layout");
            crate::hud_layout::resolve(&read, layers.len(), name, from, &mut vec![("layout".to_string(), 0)])
        };
        let report = crate::hud_layout::check_file(&doc, &base);
        for p in report.problems {
            let level = if p.error { Level::Error } else { Level::Warning };
            self.out.push(Finding::in_file(level, file, p.at, p.message));
        }
        if self.have_base {
            let content = crate::content_dir();
            for (at, path) in report.files {
                if !self.root.join(&path).is_file() && !content.join(&path).is_file() {
                    self.error(file, at, format!("no file '{path}' in the imported assets, the mods or content/"));
                }
            }
            // Retail sprites and hud.hdt offsets, per art set: in none is an error, missing from some a warning.
            let hud = crate::data::try_json(&self.root.join("hud/hud.json")).unwrap_or_default();
            let sets = crate::hud_layout::SKINS;
            for (at, name) in report.art {
                let (what, n, lacking, there): (&str, &str, Vec<&str>, &str) = match &name {
                    crate::hud_layout::ArtName::Sprite(n) => {
                        // `{faction}` is the set's own name (`ShipName_HUDComponent_Backdrop_Left_{faction}`).
                        let has = |set: &&str| {
                            let n = n.replace("{faction}", set);
                            [&self.root, &content].iter().any(|r| r.join(format!("hud/sprites/{n}/{set}.json")).is_file())
                        };
                        ("sprite", n, sets.iter().filter(|s| !has(s)).copied().collect(), "its widget is left out there")
                    }
                    crate::hud_layout::ArtName::Offset(n) => {
                        ("hud.hdt offset", n, sets.iter().filter(|s| !hud[n.replace("{faction}", s).as_str()][**s]["TopLeft X"].is_number()).copied().collect(), "it reads 0 there")
                    }
                    crate::hud_layout::ArtName::Value(g, k) => {
                        let has = |set: &&str| [*set, "_"].iter().any(|s| hud[g.as_str()][*s][k.as_str()].is_number());
                        ("hud.hdt number", k.as_str(), sets.iter().filter(|s| !has(s)).copied().collect(), "it reads 0 there")
                    }
                    crate::hud_layout::ArtName::BarPart(n) => {
                        let has = |set: &&str| {
                            let bar = crate::data::try_json(&self.root.join(format!("hud/bar/{}.json", set.to_lowercase()))).unwrap_or_default();
                            bar["parts"].as_array().is_some_and(|ps| ps.iter().any(|p| p["sprite"] == n.as_str()))
                        };
                        ("main bar part", n, sets.iter().filter(|s| !has(s)).copied().collect(), "it reads 0 there")
                    }
                    crate::hud_layout::ArtName::Slice(n) => {
                        let has = |set: &&str| {
                            let strip = format!("hud/tex/slice_{n}_{}_nocursor.png", set.to_lowercase());
                            [&self.root, &content].iter().any(|r| r.join(&strip).is_file())
                        };
                        ("slice group", n, sets.iter().filter(|s| !has(s)).copied().collect(), "its widget is left out there")
                    }
                };
                if lacking.len() == sets.len() {
                    self.error(file, at, format!("no {what} '{n}' in the imported assets"));
                } else if !lacking.is_empty() {
                    let message = format!("{what} '{n}' is missing from the {} art: {there}", lacking.join(", "));
                    self.out.push(Finding::in_file(Level::Warning, file, at, message));
                }
            }
        }
    }

    /// `data/lights.json` as the battle reads it (merged over the base): every entry the game would leave out, by file and field.
    fn scenery_lights(&mut self) {
        let file = crate::data::lamps::SCENERY_LIGHTS;
        if !self.dir.join(file).is_file() {
            return;
        }
        for problem in crate::data::lamps::read_scenery(&self.root).1 {
            let message = problem.strip_prefix(&format!("{file}: ")).unwrap_or(&problem).to_string();
            self.error(file, "", message);
        }
    }

    /// Every map the mod brings: a skirmish map (no campaign map, no `mission.json`) against what the lobby needs to start it (`menu::lobby_check_folder`),
    /// and what any `map.json` points at ([`map_index_findings`]); warnings the base game's own map has too are marked inherited.
    fn skirmish_maps(&mut self) {
        let maps = self.dir.join("maps");
        let mut ids: Vec<String> =
            std::fs::read_dir(&maps).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect();
        ids.sort();
        for id in ids {
            let Some(map) = crate::data::try_json(&self.root.join("maps").join(&id).join("map.json")) else { continue };
            let file = format!("maps/{id}/map.json");
            let mission = self.root.join("maps").join(&id).join("mission.json").is_file();
            for (path, message) in crate::menu::lobby_check_folder(&map, mission).problems {
                self.error(&file, path, message);
            }
            let mut found = map_index_findings(&self.root, &id, &map, self.have_base);
            if let Some(base) = &self.base
                && let Some(base_map) = crate::data::try_json(&base.join("maps").join(&id).join("map.json"))
            {
                mark_inherited(&mut found, &map_index_findings(base, &id, &base_map, true));
            }
            self.out.extend(found);
        }
    }

    /// Gun, bullet, effect and sound names the mod's own files use, against the merged tables and folders. Needs the base.
    fn references(&mut self, files: &[PathBuf]) {
        let sounds = sound_stems(&self.root);
        let fx_exists = |n: &str| self.root.join(format!("fx/{n}.json")).is_file();
        let mut findings = vec![];
        let mut fx = |file: &str, path: JsonPath, name: Option<&str>, is_sound: bool| {
            let Some(name) = name.filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("none")) else { return };
            let found = if is_sound { sounds.contains(&name.to_lowercase()) } else { fx_exists(name) };
            if !found {
                let what = if is_sound { "sound (no sound/**/<name>.ogg)" } else { "effect (no fx/<name>.json)" };
                findings.push(Finding::in_file(Level::Warning, file, path, format!("'{name}' is not a {what} in the game or the mods")));
            }
        };
        for f in files {
            let name = f.to_string_lossy().replace('\\', "/");
            // Only JSON files name effects and sounds; shaders, binaries and pictures are not read (try_json would report each).
            if !name.ends_with(".json") {
                continue;
            }
            let Some(doc) = crate::data::try_json(&self.dir.join(f)).filter(Value::is_object) else { continue };
            let s = |v: &Value| v.as_str().map(String::from);
            if schema_of(&name) == Some("ship.schema.json") {
                for k in ["explosion_fx", "repair_fx"] {
                    fx(&name, JsonPath::from(k), s(&doc[k]).as_deref(), false);
                }
                for (i, n) in doc["engine_snd"].as_array().into_iter().flatten().enumerate() {
                    fx(&name, JsonPath::from("engine_snd").index(i), n.as_str(), true);
                }
                for key in ["engines", "wakes"] {
                    for (i, e) in doc[key].as_array().into_iter().flatten().enumerate() {
                        fx(&name, JsonPath::from(key).index(i).key("fx"), e["fx"].as_str(), false);
                    }
                }
                for (label, sec) in doc["sections"].as_object().into_iter().flatten() {
                    fx(&name, JsonPath::from("sections").key(label.as_str()).key("destruct").key("fx"), sec["destruct"]["fx"].as_str(), false);
                    fx(&name, JsonPath::from("sections").key(label.as_str()).key("debris_fx"), sec["debris_fx"].as_str(), false);
                }
            } else if name == "data/weapons/guns.json" {
                for (gun, g) in doc.as_object().into_iter().flatten().filter(|(_, g)| g.is_object()) {
                    fx(&name, JsonPath::default().key(gun.as_str()).key("MuzzleFlashEffect"), g["MuzzleFlashEffect"].as_str(), false);
                    fx(&name, JsonPath::default().key(gun.as_str()).key("SoundName"), g["SoundName"].as_str(), true);
                }
            } else if name == "data/weapons/bullets.json" {
                for (bullet, b) in doc.as_object().into_iter().flatten().filter(|(_, b)| b.is_object()) {
                    for k in ["hit_fx", "bullet_fx"] {
                        fx(&name, JsonPath::default().key(bullet.as_str()).key(k), b[k].as_str(), false);
                    }
                    for (material, list) in b["impact_snd"].as_object().into_iter().flatten() {
                        for (i, n) in list.as_array().into_iter().flatten().enumerate() {
                            fx(&name, JsonPath::default().key(bullet.as_str()).key("impact_snd").key(material.as_str()).index(i), n.as_str(), true);
                        }
                    }
                    fx(&name, JsonPath::default().key(bullet.as_str()).key("travel_snd").index(0), b["travel_snd"][0].as_str(), true);
                    for (material, n) in b["ricochet_snd"].as_object().into_iter().flatten() {
                        fx(&name, JsonPath::default().key(bullet.as_str()).key("ricochet_snd").key(material.as_str()), n.as_str(), true);
                    }
                    for (i, c) in b["cluster"].as_array().into_iter().flatten().enumerate() {
                        let at = JsonPath::default().key(bullet.as_str()).key("cluster").index(i);
                        fx(&name, at.clone().key("effect"), c["effect"].as_str().filter(|e| !e.is_empty()), false);
                        fx(&name, at.key("sound"), c["sound"].as_str().filter(|e| !e.is_empty()), true);
                    }
                }
            }
        }
        self.out.extend(findings);
        // Every gun entry the mod touches fires a bullet that exists.
        let bullets: Vec<String> = resolved_table(&self.root, crate::data::BULLETS).0.keys().cloned().collect();
        let guns = Value::Object(resolved_table(&self.root, crate::data::GUNS).0);
        if let Some(mine) = crate::data::try_json(&self.dir.join("data/weapons/guns.json")).filter(Value::is_object) {
            for gun in mine.as_object().into_iter().flatten().map(|(k, _)| k).filter(|k| *k != "$schema") {
                if let Some(bullet) = guns[gun.as_str()]["BulletTypeName_Primary"].as_str().filter(|b| !bullets.iter().any(|x| x == b)) {
                    let best = nearest(bullet, bullets.iter().map(String::as_str)).map(String::from);
                    self.with_hint(
                        Level::Error,
                        "data/weapons/guns.json",
                        JsonPath::default().key(gun.as_str()).key("BulletTypeName_Primary"),
                        format!("bullet '{bullet}' is not in data/weapons/bullets.json"),
                        best.as_deref(),
                    );
                }
            }
        }
    }

    /// The gun and bullet entries the mod brings or changes, in the merged tables: every field the loader needs and the entry lacks (all
    /// of them, not the first), each at its own place (`/Gun_X/visual/pivot` in `data/weapons/guns.json`), then whatever else the loader
    /// refuses in the entry. Needs the base: without it a partial entry may be a change of a retail one. Returns whether it reported.
    fn weapons(&mut self) -> bool {
        if !self.have_base {
            return false;
        }
        let schemas = crate::data::schemas();
        let before = self.out.iter().filter(|f| f.level == Level::Error).count();
        for (file, schema_file, is_bullet) in [(crate::data::GUNS, "guns.schema.json", false), (crate::data::BULLETS, "bullets.schema.json", true)] {
            let Some(mine) = crate::data::try_json(&self.dir.join(file)).filter(Value::is_object) else { continue };
            let (merged, unresolved) = resolved_table(&self.root, file);
            let Some((_, schema)) = schemas.iter().find(|(n, _)| *n == schema_file) else { continue };
            for key in mine.as_object().into_iter().flatten().map(|(k, _)| k).filter(|k| *k != "$schema") {
                if let Some((_, why)) = unresolved.iter().find(|(name, _)| name == key) {
                    // An unknown parent gets the nearest entry name as a hint.
                    let parent = merged.get(key.as_str()).and_then(|e| e["extends"].as_str()).filter(|p| !merged.contains_key(*p));
                    let best = parent.and_then(|p| nearest(p, merged.keys().map(String::as_str).filter(|k| *k != key && *k != "$schema"))).map(String::from);
                    self.with_hint(Level::Error, file, JsonPath::default().key(key.as_str()).key("extends"), why.clone(), best.as_deref());
                    continue;
                }
                let entry = merged.get(key.as_str()).unwrap_or(&Value::Null);
                if !entry.is_object() {
                    self.error(file, JsonPath::default().key(key.as_str()), format!("the entry must be an object, not {entry}"));
                    continue;
                }
                let mut missing = vec![];
                missing_required(schema, &schema["$defs"]["entry"], entry, &mut vec![], &mut missing);
                for path in &missing {
                    let at = path.iter().fold(JsonPath::default().key(key.as_str()), |p, k| p.key(k.as_str()));
                    self.error(file, at, format!("the game needs `{}` in this entry (a new entry must state every required field)", path.join(".")));
                }
                if missing.is_empty() {
                    let loaded =
                        if is_bullet { crate::data::bullet_from_value(key, entry.clone()).map(|_| ()) } else { crate::data::gun_from_value(key, entry.clone()).map(|_| ()) };
                    if let Err(e) = loaded {
                        self.error(file, JsonPath::default().key(key.as_str()), e);
                    }
                }
            }
        }
        self.out.iter().filter(|f| f.level == Level::Error).count() > before
    }

    /// The ships the mod brings or changes: what their sections, mounts and engines name, against the model and the weapon tables.
    fn ships(&mut self, files: &[PathBuf], weapons_reported: bool) {
        let ids: BTreeSet<String> = files
            .iter()
            .filter_map(|f| {
                let parts: Vec<_> = f.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                (parts.len() == 3 && parts[0] == "ships" && parts[2] == "ship.json").then(|| parts[1].clone())
            })
            .collect();
        let loaded = self.have_base.then(|| crate::data::try_load_weapons(&self.root));
        if let Some(Err(e)) = &loaded {
            let weapons = ["guns", "bullets"].iter().any(|k| self.dir.join(format!("data/weapons/{k}.json")).is_file());
            if weapons && !weapons_reported {
                // The loader names the file of the entry it stopped at; the entry itself is not known here.
                let file = if e.contains("bullets.json") { "data/weapons/bullets.json" } else { "data/weapons/guns.json" };
                self.error(file, "", self.tidy(e));
            }
        }
        for id in ids {
            let file = format!("ships/{id}/ship.json");
            let Some(ship) = crate::data::try_json(&self.root.join(&file)).filter(Value::is_object) else { continue };
            let before = self.out.iter().filter(|f| f.level == Level::Error).count();
            self.ship_names(&id, &file, &ship);
            self.mixed_banks(&file, &ship);
            self.ship_listing(&id, &file, &ship);
            self.ship_kind(&id, &file);
            let new = self.base.as_ref().is_some_and(|b| !b.join(&file).is_file()) && !crate::data::try_json(&self.dir.join(&file)).is_some_and(|m| m.get("extends").is_some());
            if new {
                self.new_ship_fields(&file, &ship);
            }
            let errors_here = self.out.iter().filter(|f| f.level == Level::Error).count() > before;
            // What the checks above did not see: whatever else the loader refuses (a wrong type, a bad `crew_nodes` name). When the
            // weapon tables do not load, the ship is still loaded, without looking its guns up, so its own errors show too.
            let result = match &loaded {
                Some(Ok((guns, _))) => Some(crate::data::try_load_class(&self.root, &id, guns)),
                Some(Err(_)) => Some(crate::data::try_load_class_without_weapons(&self.root, &id)),
                None => None,
            };
            if let (false, Some(Err(e))) = (errors_here, result) {
                let message = self.tidy(&e);
                self.error(&file, "", format!("the game cannot load this ship: {message}"));
            }
        }
    }

    /// A kind key (`kind`, `takes_owner`, `armed`: `scenario::ClassKind`) the mod's own `ship.json` sets against what the class's name
    /// says: a warning, where the name says something (a kind other than `other`, or `true`). The key wins; a free name that the
    /// name rule reads as nothing is what the keys are for, and is not reported.
    fn ship_kind(&mut self, id: &str, file: &str) {
        use crate::scenario::{ClassKind, SceneryKind};
        let Some(own) = crate::data::try_json(&self.dir.join(file)) else { return };
        let (named, set) = (ClassKind::by_name(id), ClassKind::over(&own, ClassKind::by_name(id)));
        let says = |key: &'static str, a: Value, b: Value| (own.get(key).is_some() && a != b && b != Value::Bool(false) && b != "other").then_some((key, a, b));
        let to = |k: SceneryKind| serde_json::to_value(k).unwrap_or_default();
        let found = [
            says("kind", to(set.kind), to(named.kind)),
            says("takes_owner", set.takes_owner.into(), named.takes_owner.into()),
            says("armed", set.armed.into(), named.armed.into()),
        ];
        for (key, value, by_name) in found.into_iter().flatten() {
            let message = format!("`{key}` is {value} here, but the name '{id}' reads as {by_name} (PROVISIONAL name rule); the key wins");
            self.warn(file, key, message);
        }
    }

    /// What the menus make of a ship: a ship flagged for the fleet screen (`skirmish`) whose `race` is no fleet race is never offered;
    /// with imported assets, a `display_name` with no text in the merged `menu/strings.json` shows the ship's id instead. Warnings.
    fn ship_listing(&mut self, id: &str, file: &str, ship: &Value) {
        let race = ship["race"].as_str().unwrap_or_default();
        if ship["skirmish"] == true && crate::scenario::Race::from_class(race).is_none() {
            let fleet: Vec<&str> = crate::scenario::Race::PLAYABLE.iter().filter_map(|r| r.class_name()).collect();
            let message = format!(
                "the ship is flagged for the fleet screen (`skirmish`), but its race '{race}' is not a fleet race ({}): the fleet screen never offers it",
                fleet.join(", ")
            );
            self.warn(file, "race", message);
        }
        if let (true, Some(name)) = (self.have_base, ship["display_name"].as_str()) {
            let strings = crate::data::try_json(&self.root.join("menu/strings.json")).unwrap_or_default();
            if !strings[name].is_string() {
                let shown = crate::menu::shown_ship_name(id, None, &strings);
                self.warn(
                    file,
                    "display_name",
                    format!("'{name}' has no text in menu/strings.json: the menus show \"{shown}\" instead (add the string to the mod's menu/strings.json)"),
                );
            }
        }
    }

    /// PROVISIONAL: a ship that extends nothing (`data::SHIP_REQUIRED_NEW`) must state the fields the loader would otherwise fill in
    /// silently, each missing one at its own place, and a non-empty `race`. `ship` is the merged file.
    fn new_ship_fields(&mut self, file: &str, ship: &Value) {
        for key in crate::authoring::required_new(file) {
            let path = key.split('.').fold(JsonPath::default(), |p, k| p.key(k));
            let value = key.split('.').try_fold(ship, |v, k| v.get(k));
            match value {
                None => self.error(file, path, format!("a new ship must state `{key}` (the loader would silently default it; a ship that extends another one inherits it)")),
                Some(v) if key == "race" && v.as_str().is_some_and(|r| r.trim().is_empty()) => {
                    self.error(
                        file,
                        path,
                        "`race` is empty: the race picks the ship's crew faces and voices, outfits, sails and trails, so a new ship must name one (such as Navy or Pirate)".into(),
                    );
                }
                Some(_) => {}
            }
        }
    }

    /// An error text of the loader with the folders taken out of its paths (the scratch overlay and the mod), and the
    /// `(source <path>)` the loader adds to a path it has already named.
    fn tidy(&self, text: &str) -> String {
        let mut text = text.to_string();
        // Made once the overlay is built (its folder is part of them); before that, made for this message only.
        let early;
        let spellings = if self.root.as_os_str().is_empty() {
            early = folder_spellings(&[self.dir]);
            &early
        } else {
            self.spellings.get_or_init(|| folder_spellings(&[&self.root, self.dir]))
        };
        for spelling in spellings {
            text = text.replace(spelling.as_str(), "");
        }
        while let Some(i) = text.find(" (source ") {
            let Some(len) = text[i..].find(')') else { break };
            text.replace_range(i..=i + len, "");
        }
        text
    }

    fn ship_names(&mut self, id: &str, file: &str, ship: &Value) {
        // The model the loader derives from: the ship's own, or a base's scenery model (`data::ship_models`).
        let (_, model_file) = crate::data::ship_models(&self.root, id, ship["model"].as_str(), ship["geometry"].as_str(), ship["scene"].as_str());
        let facts = std::fs::read(self.root.join(&model_file)).ok().and_then(|b| derive::read(&b));
        let geometry = ship["geometry"].as_str().unwrap_or(id);
        // The layers a section may name: a `geometry.json` when there is one, else the model's meshes.
        let layers: Option<Vec<String>> = crate::data::try_json(&self.root.join(format!("ships/{geometry}/geometry.json")))
            .and_then(|g| g.as_object().map(|m| m.keys().cloned().collect()))
            .or_else(|| facts.as_ref().map(|f| f.layers.iter().map(|l| l.name.clone()).collect()));
        let explicit: Vec<(&String, &Value)> = ship["sections"].as_object().map(|m| m.iter().collect()).unwrap_or_default();
        let section_layers: Vec<String> = if explicit.is_empty() {
            facts.iter().flat_map(|f| f.layers.iter()).filter(|l| !derive::is_damage_layer(&l.name)).map(|l| l.name.clone()).collect()
        } else {
            explicit.iter().filter_map(|(_, s)| s["layer"].as_str().map(String::from)).collect()
        };
        if let Some(layers) = &layers {
            for (label, s) in &explicit {
                if let Some(layer) = s["layer"].as_str().filter(|l| !layers.contains(&l.to_string())) {
                    let best = nearest(layer, layers.iter().map(String::as_str)).map(String::from);
                    self.with_hint(
                        Level::Error,
                        file,
                        JsonPath::from("sections").key(label.as_str()).key("layer"),
                        format!("layer '{layer}' is not a layer of the model {model_file}"),
                        best.as_deref(),
                    );
                }
            }
        }
        let known = |l: &str| section_layers.iter().any(|x| x == l);
        for (label, s) in &explicit {
            for (i, adj) in s["adjacent"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate() {
                if !known(adj) {
                    let best = nearest(adj, section_layers.iter().map(String::as_str)).map(String::from);
                    self.with_hint(
                        Level::Warning,
                        file,
                        JsonPath::from("sections").key(label.as_str()).key("adjacent").index(i),
                        format!("'{adj}' is the layer of no section; the game ignores it"),
                        best.as_deref(),
                    );
                }
            }
        }
        // `parent_layer` of mounts and engines names a section's layer; anything else leaves them attached to no section.
        let mut parents = vec![];
        for (label, g) in ship["guns"].as_object().into_iter().flatten() {
            parents.push((JsonPath::from("guns").key(label.as_str()).key("parent_layer"), g["parent_layer"].as_str()));
        }
        for (i, e) in ship["engines"].as_array().into_iter().flatten().enumerate() {
            parents.push((JsonPath::from("engines").index(i).key("parent_layer"), e["parent_layer"].as_str()));
        }
        for (path, parent) in parents {
            if let Some(l) = parent.filter(|l| !known(l)) {
                let best = nearest(l, section_layers.iter().map(String::as_str)).map(String::from);
                self.with_hint(Level::Warning, file, path, format!("'{l}' is the layer of no section; the mount is attached to none"), best.as_deref());
            }
        }
        // A damaged variant is shown only for a swappable section of its layer (the rule of `combat::damage`'s swap); else never.
        // Sections derived from the model are all swappable.
        let swappable: Vec<&String> = if explicit.is_empty() {
            section_layers.iter().collect()
        } else {
            explicit.iter().filter(|(_, s)| s["swappable"] != false).filter_map(|(_, s)| s["layer"].as_str()).filter_map(|l| section_layers.iter().find(|x| *x == l)).collect()
        };
        for l in facts.iter().flat_map(|f| f.layers.iter()).filter(|l| !l.name.contains('.')) {
            let Some(base) = derive::damaged_layer(&l.name) else { continue };
            if !swappable.iter().any(|s| s.eq_ignore_ascii_case(&base)) {
                let best = nearest(&base, swappable.iter().map(|s| s.as_str())).map(String::from);
                self.with_hint(
                    Level::Warning,
                    &model_file,
                    l.name.as_str(),
                    format!("'{}' is a damaged variant of '{base}', which is the layer of no swappable section, so it is never shown", l.name),
                    best.as_deref(),
                );
            }
        }
        // `boarding` of a type the retail boarding table lists: the table's points are used (`boarding::register`).
        if ship["boarding"].is_array() && crate::data::try_json(&self.root.join("data/boarding.json")).is_some_and(|t| !t[id].is_null()) {
            self.warn(file, JsonPath::from("boarding"), "data/boarding.json lists this type, so its points (and its crew) are used, not these".to_string());
        }
        // Mounts: the gun, and a hardpoint node for a mount that gives no place.
        let guns: Option<Vec<String>> = self
            .have_base
            .then(|| crate::data::try_json(&self.root.join("data/weapons/guns.json")).and_then(|g| g.as_object().map(|m| m.keys().cloned().collect())).unwrap_or_default());
        let nodes: Vec<&derive::Point> = facts.iter().flat_map(|f| f.points.iter()).filter(|p| p.kind == "GunPlacement").collect();
        for (label, g) in ship["guns"].as_object().into_iter().flatten() {
            // The loader needs both keys of every mount (`MountDoc`): say which one is missing, at the mount.
            let lacking: Vec<&str> = ["gun", "arc_deg"].into_iter().filter(|k| g.get(*k).is_none_or(Value::is_null)).collect();
            if !lacking.is_empty() {
                let what = lacking.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(" and ");
                let message = format!("the mount has no {what}: the game cannot load the ship (a mount needs the gun it fits and its firing arc in degrees)");
                self.error(file, JsonPath::from("guns").key(label.as_str()), message);
            }
            if let (Some(guns), Some(gun)) = (&guns, g["gun"].as_str())
                && !guns.iter().any(|x| x == gun)
            {
                let best = nearest(gun, guns.iter().map(String::as_str)).map(String::from);
                self.with_hint(Level::Error, file, JsonPath::from("guns").key(label.as_str()).key("gun"), format!("gun '{gun}' is not in data/weapons/guns.json"), best.as_deref());
            }
            let path = JsonPath::from("guns").key(label.as_str()).key("bank");
            if !g["bank"].is_null() && !g["bank"].is_string() {
                self.error(file, path.clone(), format!("{} is no bank: write it as a string, such as \"Bank03\" (the game cannot load the ship)", g["bank"]));
            } else if let Some(bank) = g["bank"].as_str().filter(|b| !crate::data::bank_well_formed(b)) {
                match crate::data::bank_number(bank) {
                    None => self.error(file, path, format!("'{bank}' is no bank: write `Bank` and its number, such as \"Bank03\" (the game takes it as bank 0)")),
                    Some(n) => self.warn(file, path, format!("'{bank}' is read as bank {n}; write it \"Bank{n:02}\"")),
                }
            }
            if g["pos"].is_array() && g["rot"].is_array() {
                continue;
            }
            if facts.is_none() && !self.have_base {
                continue; // the model may be a retail one this check cannot read
            }
            match facts.as_ref().and_then(|f| derive::mount_node(f, label)) {
                Some(node) if node.inferred => self.warn(
                    file,
                    JsonPath::from("guns").key(label.as_str()),
                    format!("the node '{}' of {model_file} is taken as this mount's hardpoint only because its name contains 'mount', 'lancer' or 'turret'; give the node the extra `kind` = \"GunPlacement\" so it does not depend on its name", node.name),
                ),
                Some(_) => {}
                None => {
                    let like = nodes.iter().find(|p| {
                        let (a, b) = (p.name.to_lowercase(), label.to_lowercase());
                        a.contains(&b) || b.contains(&a)
                    });
                    let tail = like.map_or_else(String::new, |p| format!(" (the node '{}' only contains the name; the match is by the whole name, ignoring case)", p.name));
                    self.error(file, JsonPath::from("guns").key(label.as_str()), format!("has no pos/rot and the model has no hardpoint node named '{label}'{tail}"));
                }
            }
        }
    }

    /// A bank whose mounts name different guns: a warning at the first mount whose gun differs from the bank's first. The original
    /// keeps one gun per bank (docs/re/skirmish-setup.md "Arms tab"; unchecked against play), and the Arms screen swaps a whole bank.
    /// `ship` is the merged file; only banks the mounts name are compared (a derived bank holds one mount), read as the loader reads
    /// them (one it cannot read is bank 0).
    fn mixed_banks(&mut self, file: &str, ship: &Value) {
        let mut first: Vec<(usize, &str, &str)> = vec![];
        for (label, g) in ship["guns"].as_object().into_iter().flatten() {
            let (Some(bank), Some(gun)) = (g["bank"].as_str().map(|b| crate::data::bank_number(b).unwrap_or(0)), g["gun"].as_str()) else { continue };
            match first.iter().find(|f| f.0 == bank) {
                None => first.push((bank, label, gun)),
                Some(&(_, other, stock)) if stock != gun => {
                    let message = format!(
                        "bank {bank} mixes guns: '{gun}' here, '{stock}' on '{other}'; the original gives every mount of a bank the same gun and its Arms screen swaps the whole bank (PROVISIONAL)"
                    );
                    self.warn(file, JsonPath::from("guns").key(label.as_str()).key("gun"), message);
                }
                Some(_) => {}
            }
        }
    }

    /// Every `maps/<id>/` the mod brings, through the mission checker, with the checks only `--check-mod` adds.
    fn missions(&mut self) {
        let maps = self.dir.join("maps");
        let mut ids: Vec<String> =
            std::fs::read_dir(&maps).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect();
        ids.sort();
        let sounds = self.have_base.then(|| sound_stems(&self.root));
        let models = self.have_base.then(|| model_files(&self.root));
        let base_sounds = std::cell::OnceCell::new();
        let base_models = std::cell::OnceCell::new();
        for id in ids {
            let dir = self.root.join("maps").join(&id);
            // The same map in the base game, when the mod touches a retail one: its own warnings are not the mod's.
            let base_dir = self.base.as_ref().map(|b| b.join("maps").join(&id)).filter(|d| d.is_dir());
            let Some(rules) = crate::rules::cli::rules_file(&dir) else {
                // A map with no rules: only what `map.json` alone can say.
                if base_dir.as_ref().is_some_and(|bd| same_file(&dir.join("map.json"), &bd.join("map.json"))) {
                    continue;
                }
                let mut found = found_in(&dir, &id);
                if let Some(bd) = &base_dir {
                    mark_inherited(&mut found, &found_in(bd, &id));
                }
                self.out.extend(found);
                continue;
            };
            let rules_name = rules.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            if let Some(bd) = &base_dir
                && ["map.json", "media.json", rules_name.as_str()].iter().all(|f| same_file(&dir.join(f), &bd.join(f)))
            {
                continue; // the merged files are the base's own: nothing of the mod to check
            }
            let mut found = match map_findings(&self.root, &dir, &id, &rules_name, sounds.as_ref(), models.as_ref()) {
                Ok(found) => found,
                Err(e) => {
                    self.error(&format!("maps/{id}/{rules_name}"), "", e);
                    continue;
                }
            };
            if let (Some(bd), Some(base)) = (&base_dir, &self.base) {
                let (bs, bm) = (base_sounds.get_or_init(|| sound_stems(base)), base_models.get_or_init(|| model_files(base)));
                if let Ok(inherited) = map_findings(base, bd, &id, &rules_name, Some(bs), Some(bm)) {
                    mark_inherited(&mut found, &inherited);
                }
            }
            self.out.extend(found);
        }
    }
}

/// Everything `--check-mod` says about the map folder `dir` (`maps/<id>` under `root`, which is where ships, sounds and models are looked
/// up; `sounds`/`models` are `None` without imported assets): the mission checker's findings and the extra warnings.
fn map_findings(root: &Path, dir: &Path, id: &str, rules_name: &str, sounds: Option<&HashSet<String>>, models: Option<&HashSet<String>>) -> Result<Vec<Finding>, String> {
    let have_sound = |f: &str| sounds.is_some_and(|s| crate::rules::cli::has_sound(root, s, f));
    let lookups: Option<(&Path, &dyn Fn(&str) -> bool)> = sounds.map(|_| (root, &have_sound as &dyn Fn(&str) -> bool));
    let (problems, docs) = crate::rules::cli::check_map_docs(dir, lookups)?;
    let mut out: Vec<Finding> = problems
        .into_iter()
        .map(|mut f| {
            f.file = format!("maps/{}", f.file);
            f
        })
        .collect();
    // The extra checks read the caller's rules file (the mod's own name for it), as `check_map_in` may have picked the other one.
    let mission = if docs.rules_name == rules_name {
        docs.mission
    } else {
        let Some(mission) = crate::data::try_json(&dir.join(rules_name)) else { return Ok(out) };
        mission
    };
    let map = docs.map.unwrap_or_default();
    let mission_file = format!("maps/{id}/{rules_name}");
    out.extend(unused_definitions(&mission).into_iter().map(|f| f.with_file(&mission_file)));
    // Findings of `rules::check` name `map.json` or nothing (the rules file); here they get the map folder.
    let map_file = format!("maps/{id}/map.json");
    let placed = outside_world(&mission, &map)
        .into_iter()
        .chain(models.map(|m| missing_scenery(&map, m)).unwrap_or_default())
        .chain(duplicate_ids(&mission, &map))
        .chain(nebula_agreement(&mission, &map));
    out.extend(placed.map(|f| {
        let file = if f.file == "map.json" { map_file.clone() } else { mission_file.clone() };
        f.with_file(&file)
    }));
    Ok(out)
}

/// What `map.json` alone can say about a map folder `id` that has no rules file: repeated world object ids.
fn map_only_findings(map: &Value, id: &str) -> Vec<Finding> {
    duplicate_ids(&Value::Null, map).into_iter().map(|f| f.with_file(&format!("maps/{id}/map.json"))).collect()
}

/// [`map_only_findings`] of the folder `dir`'s own `map.json`.
fn found_in(dir: &Path, id: &str) -> Vec<Finding> {
    crate::data::try_json(&dir.join("map.json")).map(|map| map_only_findings(&map, id)).unwrap_or_default()
}

/// Both files are missing, or both are there with the same bytes.
fn same_file(a: &Path, b: &Path) -> bool {
    std::fs::read(a).ok() == std::fs::read(b).ok()
}

/// What makes two findings the same one for inheritance: the file, the place (JSON pointer, or the rule by name, its list and field,
/// never by index: indices shift when a mod adds rules), and the message.
fn inherit_key(f: &Finding) -> (String, String, String, String, Option<String>, String) {
    (f.file.clone(), f.pointer.clone(), f.rule.clone(), f.field.clone(), f.list.clone(), f.message.clone())
}

/// Sets `inherited` on each warning of `found` that the base game's own run (`base`) has too. Each base warning covers one mod warning,
/// so a mod that repeats a retail warning gets the extra copy as its own. Errors are never marked.
fn mark_inherited(found: &mut [Finding], base: &[Finding]) {
    let mut left: std::collections::HashMap<_, usize> = std::collections::HashMap::new();
    for f in base.iter().filter(|f| f.level == Level::Warning) {
        *left.entry(inherit_key(f)).or_default() += 1;
    }
    for f in found.iter_mut().filter(|f| f.level == Level::Warning) {
        if let Some(n) = left.get_mut(&inherit_key(f)).filter(|n| **n > 0) {
            *n -= 1;
            f.inherited = true;
        }
    }
}

/// What the `map.json` of map `id` (`map`, merged, under `root`) points at: a player's `team` that is no index of `teams` and the
/// `player` of an object that takes an owner (`scenario::ClassKind`) that is no index of the owners (the map's `players`, or its
/// `mission.json` `players` when it has one) are errors. With `lookups` (the imported assets are there): a mine `type` that is no
/// bullet of the merged `bullets.json` is an error; a base (an object that takes an owner) whose type is no ship class (exact case), or a class
/// with no guns, stays plain scenery (it never fires and cannot be boarded), and one with no `id` cannot be named by a script:
/// warnings (PROVISIONAL: retail has gunless bases).
fn map_index_findings(root: &Path, id: &str, map: &Value, lookups: bool) -> Vec<Finding> {
    let file = format!("maps/{id}/map.json");
    let mut out = vec![];
    let mut push = |level: Level, path: JsonPath, message: String| out.push(Finding::in_file(level, &file, path, message));
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (players, teams) = (list(&map["players"]), list(&map["teams"]));
    for (i, p) in players.iter().enumerate() {
        if let Some(t) = p["team"].as_i64().filter(|&t| t >= 0 && t as usize >= teams.len()) {
            let message = format!("team {t} is not an index of `teams` (the map has {} team(s); -1 is none): the lobby finds no fleet type or team name for it", teams.len());
            push(Level::Error, JsonPath::from("players").index(i).key("team"), message);
        }
    }
    let mission = crate::data::try_json(&root.join("maps").join(id).join("mission.json"));
    let (owners, whose) = match mission.as_ref().and_then(|m| m["players"].as_array()) {
        Some(list) => (list.len(), "the players of the map's mission.json"),
        None => (players.len(), "the map's `players`"),
    };
    let objects = list(&map["objects"]);
    let classes = std::cell::OnceCell::<std::collections::HashSet<String>>::new();
    for (i, o) in objects.iter().enumerate() {
        let ty = o["type"].as_str().unwrap_or_default();
        if !crate::scenario::ClassKind::in_root(root, ty).takes_owner {
            continue;
        }
        if let Some(p) = o["player"].as_i64().filter(|&p| p >= 0 && p as usize >= owners) {
            let message = format!("owner {p} is not an index of {whose} ({owners} of them; -1 is none): the object belongs to nobody and never fires");
            push(Level::Error, JsonPath::from("objects").index(i).key("player"), message);
        }
        if !lookups {
            continue;
        }
        // The class ids, matched exactly: a case-insensitive file system would open the `ship.json` of a `type` that differs only in
        // case, which a case-sensitive one (Linux, a peer in a network battle) does not.
        let exact = classes.get_or_init(|| crate::data::ship_ids(root).into_iter().collect()).contains(ty);
        let class = exact.then(|| crate::data::try_json(&root.join("ships").join(ty).join("ship.json"))).flatten();
        match class {
            None => push(
                Level::Warning,
                JsonPath::from("objects").index(i).key("type"),
                format!(
                    "'{ty}' is no ship class (no ships/{ty}/ship.json; a class id matches its folder's name in exact case): this base stays plain scenery, never fires and cannot be boarded"
                ),
            ),
            Some(c) if c["guns"].as_object().is_none_or(serde_json::Map::is_empty) => push(
                Level::Warning,
                JsonPath::from("objects").index(i).key("type"),
                format!("the ship class '{ty}' has no `guns`: this base stays plain scenery, never fires and cannot be boarded"),
            ),
            Some(_) => {}
        }
        if o["id"].as_i64().is_none() {
            push(Level::Warning, JsonPath::from("objects").index(i), "this base has no `id`: no script rule or end condition can name it".into());
        }
    }
    if lookups {
        let bullets = resolved_table(root, crate::data::BULLETS).0;
        for (i, m) in list(&map["mines"]).iter().enumerate() {
            if let Some(ty) = m["type"].as_str().filter(|t| !bullets.contains_key(*t)) {
                let best = nearest(ty, bullets.keys().map(String::as_str)).map(String::from);
                let mut f = Finding::in_file(
                    Level::Error,
                    &file,
                    JsonPath::from("mines").index(i).key("type"),
                    format!("mine type '{ty}' is not in data/weapons/bullets.json{}", did_you_mean(best.as_deref())),
                );
                f.suggestion = best;
                out.push(f);
            }
        }
    }
    out
}

/// The merged weapons table `rel` of `root` with every entry's `extends` resolved as the loader resolves it, and the entries that
/// cannot be resolved (`data::extend_entries`). Empty when the file is missing or no object.
fn resolved_table(root: &Path, rel: &str) -> (serde_json::Map<String, Value>, Vec<(String, String)>) {
    let mut table = crate::data::try_json(&root.join(rel)).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    let unresolved = crate::data::resolve_entries(rel, &mut table);
    (table, unresolved)
}

/// The schema file (`authoring::schemas`) that describes the mod file at `rel`, if any.
/// The paths (below the entry) of every `required` field of `node` that `value` lacks, in the schema of `root`, going into the objects
/// that are there; an object that is missing is reported by itself.
fn missing_required(root: &Value, node: &Value, value: &Value, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    let Some(object) = value.as_object() else { return };
    for key in node["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if !object.contains_key(key) {
            out.push(at.iter().cloned().chain([key.to_string()]).collect());
        }
    }
    for (key, sub) in node["properties"].as_object().into_iter().flatten() {
        let Some(child) = object.get(key).filter(|c| c.is_object()) else { continue };
        let target = super::annotate::def_name(sub).map_or(sub, |n| &root["$defs"][n.as_str()]);
        if target["properties"].is_object() {
            at.push(key.clone());
            missing_required(root, target, child, at, out);
            at.pop();
        }
    }
}

/// A path as `shape_problems` writes it (`objects[0].pos[1]`) as a [`JsonPath`].
fn json_path(dotted: &str) -> JsonPath {
    let mut path = JsonPath::default();
    for part in dotted.split('.').filter(|p| !p.is_empty()) {
        let (key, mut rest) = part.split_once('[').map_or((part, ""), |(k, r)| (k, r));
        if !key.is_empty() {
            path = path.key(key);
        }
        while let Some((n, after)) = rest.split_once(']') {
            if let Ok(i) = n.parse() {
                path = path.index(i);
            }
            rest = after.strip_prefix('[').unwrap_or("");
        }
    }
    path
}

fn schema_of(rel: &str) -> Option<&'static str> {
    match rel {
        "mod.json" => Some("mod.schema.json"),
        "data/weapons/guns.json" => Some("guns.schema.json"),
        "data/weapons/bullets.json" => Some("bullets.schema.json"),
        "data/crew_nodes.json" => Some("crew_nodes.schema.json"),
        "data/collision.json" => Some("collision.schema.json"),
        "data/docks.json" => Some("docks.schema.json"),
        crate::data::lamps::SCENERY_LIGHTS => Some("lights.schema.json"),
        _ => {
            let parts: Vec<&str> = rel.split('/').collect();
            match parts[..] {
                ["ships", _, "ship.json"] => Some("ship.schema.json"),
                ["maps", _, "map.json"] => Some("map.schema.json"),
                ["maps", _, "mission.json"] => Some("mission.schema.json"),
                ["maps", _, "script.json"] => Some("script.schema.json"),
                ["maps", _, "media.json"] => Some("media.schema.json"),
                _ => None,
            }
        }
    }
}

/// Lower-case names of every `.ogg` under `sound/` and `maps/*/speech/` of `root`: what a sound is looked up by (`audio::sound`).
fn sound_stems(root: &Path) -> HashSet<String> {
    crate::data::AssetIndex::scan_sounds(root).into_keys().collect()
}

/// File names of every model under `models/` of `root` (`data::model` finds a scenery mesh by its file name).
fn model_files(root: &Path) -> HashSet<String> {
    crate::data::AssetIndex::scan_models(root).into_keys().collect()
}

/// The keys of `value` that the JSON Schema `root` does not list, as `(path, keys the schema lists there)`, in document order. A path
/// is `sections.Hull.layer` / `engines[0].fx`. Follows `$ref` into `$defs`; an optional type (`anyOf [T, null]`) is read as the variant
/// the value fits best. Maps with `additionalProperties` accept any key. [`unknown_key_findings`] gives the same as findings, with a
/// JSON pointer and the nearest known key.
pub fn unknown_keys(root: &Value, value: &Value) -> Vec<(String, Vec<String>)> {
    unknown_key_paths(root, value).into_iter().map(|(path, known)| (path.dotted(), known)).collect()
}

/// The unknown keys of `value` (see [`unknown_keys`]) as the warnings `--check-mod` prints for `file`: `path` and `pointer` name the
/// key, `suggestion` is the nearest key the schema lists there, when one is near.
pub fn unknown_key_findings(root: &Value, value: &Value, file: &str) -> Vec<Finding> {
    unknown_key_paths(root, value)
        .into_iter()
        .map(|(path, known)| {
            let leaf = match path.0.last() {
                Some(crate::rules::check::Segment::Key(k)) => k.clone(),
                _ => String::new(),
            };
            let best = nearest(&leaf, known.iter().map(String::as_str)).map(String::from);
            let mut f = Finding::in_file(Level::Warning, file, path, format!("unknown key '{leaf}'; the game ignores it{}", did_you_mean(best.as_deref())));
            f.suggestion = best;
            f
        })
        .collect()
}

fn unknown_key_paths(root: &Value, value: &Value) -> Vec<(JsonPath, Vec<String>)> {
    let mut out = vec![];
    walk(root, root, value, &JsonPath::default(), &mut out);
    out
}

fn walk(root: &Value, node: &Value, value: &Value, at: &JsonPath, out: &mut Vec<(JsonPath, Vec<String>)>) {
    if let Some(r) = node["$ref"].as_str() {
        if let Some(target) = root.pointer(r.trim_start_matches('#')) {
            walk(root, target, value, at, out);
        }
        return;
    }
    if let Some(variants) = node["anyOf"].as_array() {
        let best = variants
            .iter()
            .filter(|v| v["type"] != "null")
            .map(|v| {
                let mut o = vec![];
                walk(root, v, value, at, &mut o);
                o
            })
            .min_by_key(Vec::len)
            .unwrap_or_default();
        out.extend(best);
        return;
    }
    let child = |key: &str| at.clone().key(key);
    match (value, node["properties"].as_object()) {
        (Value::Object(obj), Some(props)) => {
            for (k, v) in obj {
                match props.get(k) {
                    Some(p) => walk(root, p, v, &child(k), out),
                    None if node["additionalProperties"].is_object() => walk(root, &node["additionalProperties"], v, &child(k), out),
                    None => out.push((child(k), props.keys().filter(|k| *k != "$schema").cloned().collect())),
                }
            }
        }
        (Value::Object(obj), None) if node["additionalProperties"].is_object() => {
            for (k, v) in obj {
                walk(root, &node["additionalProperties"], v, &child(k), out);
            }
        }
        (Value::Array(items), _) if node.get("items").is_some() => {
            for (i, v) in items.iter().enumerate() {
                walk(root, &node["items"], v, &at.clone().index(i), out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::derive::tests::glb;
    use serde_json::json;

    fn scratch(tag: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("procyon-checkmod-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(root: &Path, rel: &str, text: impl AsRef<[u8]>) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn put_json(root: &Path, rel: &str, v: Value) {
        put(root, rel, v.to_string());
    }

    /// The findings as `file: level path: message` lines (the file and path are the data a tool would use).
    fn lines(found: &[Finding]) -> Vec<String> {
        found.iter().map(|f| format!("{}: {:?} {}: {}", f.file, f.level, f.path, f.message)).collect()
    }

    fn has(found: &[Finding], level: Level, file: &str, path: &str, needle: &str) -> bool {
        found.iter().any(|f| f.level == level && f.file == file && f.path == path && f.message.contains(needle))
    }

    fn gun() -> Value {
        json!({"MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 1, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "BulletTypeName_Primary": "B", "visual": {"base": "a", "pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1,
            "VerticalMinAngle": 0, "VerticalMaxAngle": 1, "Mount Type": "Medium Mount"})
    }

    /// A new ship's `ship.json`: every field of `SHIP_REQUIRED_NEW`, then `extra` over it.
    fn new_ship(extra: Value) -> Value {
        let mut ship =
            json!({"race": "Navy", "core_hp": 10, "points": 5, "physics": {"Mass": 1, "MaxThrust": 1, "MaxSpeed": 1, "RotationalFriction": 1, "MaxAngularAcceleration": 1}});
        ship.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        ship
    }
    fn bullet() -> Value {
        json!({"lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {"Wood": ["real"]}, "damage": {"Wood": [1, 2, 0, 0, 0]}, "hit_fx": "Real"})
    }

    /// A model with a hull, a damaged variant of a layer no section has, a node that is a gun mount by its name alone and one that
    /// merely contains a mount's name.
    fn small_model(damaged: bool) -> Vec<u8> {
        let mut bin = vec![];
        for c in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0] {
            bin.extend(c.to_le_bytes());
        }
        let json = json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 1, 2, 3]}],
            "buffers": [{"byteLength": bin.len()}], "bufferViews": [{"buffer": 0, "byteLength": bin.len()}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "nodes": [{"name": "Hull", "mesh": 0}, {"name": if damaged { "HullDamage_Two" } else { "Plank" }, "mesh": 0}, {"name": "Turret_1", "translation": [0.0, 1.0, 0.0]}, {"name": "Mount_B_aft", "translation": [0.0, 1.0, 1.0]}]
        });
        glb(json, &bin)
    }

    /// A resolved Windows path is also taken out of messages without its verbatim prefix, a network share as `\\server\share`.
    #[test]
    fn a_resolved_windows_path_is_also_spelled_without_its_prefix() {
        assert_eq!(plain_windows_path(r"\\?\C:\Temp\overlay").as_deref(), Some(r"C:\Temp\overlay"));
        assert_eq!(plain_windows_path(r"\\?\UNC\server\share\overlay").as_deref(), Some(r"\\server\share\overlay"));
        assert_eq!(plain_windows_path("/tmp/overlay"), None);
        let spellings = folder_spellings(&[Path::new("no-such-folder-here")]);
        assert_eq!(spellings, [Path::new("no-such-folder-here").join("").display().to_string()], "a folder that cannot be resolved: as given");
    }

    /// `check_mod_in` finds what `check_mod` finds, keeps its folder for the next check, and sees the mod's latest files there.
    #[test]
    fn a_check_into_a_kept_folder_finds_the_same_and_follows_the_mod() {
        let (base, m, kept) = (scratch("kept-base"), scratch("kept-mod"), scratch("kept-scratch"));
        put_json(&base, "ships/Ship_A/ship.json", new_ship(json!({})));
        put_json(&m, "mod.json", json!({"id": "kept", "name": "Kept"}));
        put_json(&m, "ships/Ship_B/ship.json", json!({"extends": "Ship_Gone"}));
        let once = check_mod_in(&m, Some(&base), &kept);
        assert_eq!(lines(&once), lines(&check_mod(&m, Some(&base))));
        assert!(has(&once, Level::Error, "ships/Ship_B/ship.json", "", "extends unknown 'Ship_Gone'"), "{:?}", lines(&once));
        assert!(kept.join("overlay").is_dir(), "the folder is kept for the next check");
        // The message names the file in the overlay, never where the overlay is, whatever spelling of the folder the tool gave
        // (here not its resolved path, as with Windows short names like `C:\Users\RUNNER~1`, or the `\\?\` prefix).
        let unresolved = check_mod_in(&m, Some(&base), &kept.join("."));
        assert_eq!(lines(&unresolved), lines(&once));
        let message = &once.iter().find(|f| f.file == "ships/Ship_B/ship.json").unwrap().message;
        let named = message.strip_prefix("extends unknown 'Ship_Gone' (no ").and_then(|m| m.strip_suffix(')')).unwrap_or_else(|| panic!("{message}"));
        assert_eq!(named.replace('\\', "/"), "ships/Ship_Gone/ship.json", "{message}");
        put_json(&m, "ships/Ship_B/ship.json", json!({"extends": "Ship_A"}));
        let again = check_mod_in(&m, Some(&base), &kept);
        assert_eq!(lines(&again), lines(&check_mod(&m, Some(&base))));
        assert!(!has(&again, Level::Error, "ships/Ship_B/ship.json", "", "extends unknown"), "the fixed file is checked, not the old one");
        for d in [base, m, kept] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_hud_layout_that_does_not_parse_is_an_error() {
        let m = scratch("layout-json");
        put(&m, "data/hud/layout.json", "not json");
        let found = lines(&check_mod(&m, None));
        assert!(found.iter().any(|l| l.starts_with("data/hud/layout.json: Error")), "{found:#?}");
        let _ = std::fs::remove_dir_all(m);
    }

    #[test]
    fn a_hud_layout_is_checked_by_name_and_place() {
        let mod_dir = scratch("layout");
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        put_json(&mod_dir, "data/hud/layout.json", json!({"screens": {"battle": [{"type": "button", "action": "pause", "show": "!pasued", "colour_": "#ffffff"}]}}));
        let found = lines(&check_mod_with(&mod_dir, None, &[]));
        let _ = std::fs::remove_dir_all(&mod_dir);
        assert!(found.contains(&"data/hud/layout.json: Error screens.battle[0].show: no condition 'pasued' (did you mean 'paused'?)".to_string()), "{found:#?}");
        assert!(
            found.contains(&"data/hud/layout.json: Warning screens.battle[0].colour_: unknown key 'colour_' (did you mean 'colour'?); nothing reads it".to_string()),
            "{found:#?}"
        );
    }

    #[test]
    fn an_open_team_map_whose_teams_lack_a_race_is_an_error_the_lobby_would_have_hit() {
        let map = |extra: Value| {
            let mut m = json!({"skirmish": true, "assemble": true, "players": [{"playable": true, "team": 0}, {"playable": true, "team": 1}],
                "teams": [{"name_id": "TEAM_A", "lock": 0, "race": 0}, {"name_id": "TEAM_B", "lock": 0}]});
            m.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            m
        };
        let run = |tag: &str, m: Value| {
            let mod_dir = scratch(tag);
            put_json(&mod_dir, "mod.json", json!({"id": "m"}));
            put_json(&mod_dir, "maps/arena/map.json", m);
            check_mod_with(&mod_dir, None, &[])
        };
        let found = run("teamrace", map(json!({})));
        let f = found.iter().find(|f| f.pointer == "/teams/1/race").unwrap_or_else(|| panic!("{found:#?}"));
        assert!(f.level == Level::Error && f.file == "maps/arena/map.json" && f.message.contains("TEAM_B") && f.message.contains("race"), "{f:?}");
        assert_eq!(found.iter().filter(|f| f.pointer.ends_with("/race")).count(), 1, "the team with a race is fine");
        // a campaign map (not listed), historical, free-for-all or complete: nothing
        for (tag, extra) in [("t1", json!({"campaign": true})), ("t2", json!({"assemble": false})), ("t3", json!({"alliance_change": true}))] {
            assert!(run(tag, map(extra)).iter().all(|f| !f.pointer.ends_with("/race")), "{tag}");
        }
        let mut fixed = map(json!({}));
        fixed["teams"][1]["race"] = json!(1);
        assert!(run("t4", fixed).iter().all(|f| !f.pointer.ends_with("/race")));
    }

    #[test]
    fn a_malformed_bank_is_an_error_and_a_bank_of_mixed_guns_a_warning() {
        let mod_dir = scratch("banks");
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        let at = |gun: &str, bank: Value| json!({"gun": gun, "arc_deg": 30, "pos": [0, 0, 0], "rot": [0, 0, 0], "bank": bank});
        let guns = json!({"Bad": at("G", "B3".into()), "Number": at("G", 3.into()), "Trailing": at("G", "Bank3 ".into()), "Fine": at("G", "Bank03".into()),
            "Same": at("G", "Bank3".into()), "Other": at("H", "Bank03".into()), "Lone": at("H", "Bank04".into()), "Free": at("H", Value::Null), "Bare": at("H", "7".into())});
        put_json(&mod_dir, "ships/Ship_Banks/ship.json", new_ship(json!({"guns": guns})));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        let ship = "ships/Ship_Banks/ship.json";
        for bad in ["Bad", "Trailing"] {
            assert!(has(&found, Level::Error, ship, &format!("guns.{bad}.bank"), "is no bank"), "{bad}: {all}");
        }
        assert!(has(&found, Level::Warning, ship, "guns.Bare.bank", "'7' is read as bank 7; write it \"Bank07\""), "{all}");
        assert!(has(&found, Level::Error, ship, "guns.Number.bank", "write it as a string"), "{all}");
        for fine in ["Fine", "Same", "Other", "Lone", "Free"] {
            assert!(found.iter().all(|f| f.pointer != format!("/guns/{fine}/bank")), "{fine}: {all}");
        }
        // Bank03 and Bank3 are one bank: its first mount has G, so H on `Other` is the one reported
        assert!(has(&found, Level::Warning, ship, "guns.Other.gun", "bank 3 mixes guns: 'H' here, 'G' on 'Fine'"), "{all}");
        assert_eq!(found.iter().filter(|f| f.message.contains("mixes guns")).count(), 1, "{all}");
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn mounts_lobby_rows_fleet_races_and_indices_are_checked_without_assets() {
        let mod_dir = scratch("lobby");
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        put_json(
            &mod_dir,
            "ships/Ship_Odd/ship.json",
            new_ship(
                json!({"race": "Civilian", "skirmish": true, "guns": {"M": {"pos": [0, 0, 0], "rot": [0, 0, 0]}, "N": {"gun": "G", "arc_deg": 30, "pos": [0, 0, 0], "rot": [0, 0, 0]}}}),
            ),
        );
        put_json(&mod_dir, "maps/empty/map.json", json!({"skirmish": true}));
        put_json(&mod_dir, "maps/nobody/map.json", json!({"skirmish": true, "players": [{"name": "A"}]}));
        put_json(
            &mod_dir,
            "maps/alone/map.json",
            json!({"skirmish": true, "assemble": true, "players": [{"playable": true, "team": 0}, {"playable": true, "team": 0}], "teams": [{"race": 0}]}),
        );
        put_json(
            &mod_dir,
            "maps/placed/map.json",
            json!({"skirmish": true, "players": [{"name": "A", "playable": true, "team": 0}, {"name": "B", "playable": true, "team": 3}], "teams": [{"race": 0}, {"race": 2}],
                "ships": [{"id": 1, "type": "Ship_X", "player": 0}], "objects": [{"type": "Base_Test", "id": 7, "player": 2}, {"type": "Rock", "player": 9}]}),
        );
        // a mission map's owners are the mission's players
        put_json(&mod_dir, "maps/quest/map.json", json!({"objects": [{"type": "Base_Test", "id": 7, "player": 1}]}));
        put_json(&mod_dir, "maps/quest/mission.json", json!({"players": ["P1", "P2"]}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        let ship = "ships/Ship_Odd/ship.json";
        assert!(has(&found, Level::Error, ship, "guns.M", "no `gun` and `arc_deg`"), "{all}");
        assert!(found.iter().all(|f| !f.pointer.starts_with("/guns/N")), "{all}");
        assert!(found.iter().all(|f| !(f.file == ship && f.message.starts_with("the game cannot load"))), "the mount's own error stands for the loader's: {all}");
        assert!(has(&found, Level::Warning, ship, "race", "not a fleet race"), "{all}");
        assert!(has(&found, Level::Error, "maps/empty/map.json", "players", "no players"), "{all}");
        assert!(has(&found, Level::Error, "maps/nobody/map.json", "players", "no player is `playable`"), "{all}");
        assert!(has(&found, Level::Error, "maps/alone/map.json", "players", "no opponent"), "{all}");
        let placed = "maps/placed/map.json";
        assert!(has(&found, Level::Error, placed, "players[1]", "no entry of `ships` names it"), "{all}");
        assert!(!has(&found, Level::Error, placed, "players[0]", "no entry of `ships`"), "{all}");
        assert!(has(&found, Level::Error, placed, "players[1].team", "team 3 is not an index of `teams`"), "{all}");
        assert!(has(&found, Level::Error, placed, "objects[0].player", "owner 2 is not an index of the map's `players`"), "{all}");
        assert!(found.iter().all(|f| f.pointer != "/objects/1/player"), "a rock takes no owner: {all}");
        assert!(found.iter().all(|f| f.file != "maps/quest/map.json"), "owner 1 of two mission players is fine: {all}");
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    /// #935: a class's `geometry.json` and `model.glb` follow `extends` (own folder or key, else the nearest ancestor's): a bare
    /// `extends` of a base with a geometry.json and no `geometry` key loads and checks clean, through a chain too, for the loader, the
    /// overlay and the authoring calls (an unsaved value too); a class with its own file or key keeps it.
    #[test]
    fn class_folder_files_follow_extends() {
        let (base, mod_dir, root) = (scratch("files-base"), scratch("files-mod"), scratch("files-overlay"));
        let deck = json!({"Deck": {"layer": "Hull", "material": "Stone", "hp": 1, "core_pct": 1, "vital_ship": true, "vital_speed": false, "vital_turn": false}});
        let hull = |x: i32| json!({"Hull": {"aabb": [[0, 0, 0], [x, 1, 1]], "tris": [0, 0, 0, x, 0, 0, 0, 1, 0]}});
        put_json(&base, "ships/Base_P/ship.json", new_ship(json!({"scene": "Fort", "sections": deck})));
        put_json(&base, "ships/Base_P/geometry.json", hull(1));
        put_json(&base, "ships/Base_Other/geometry.json", hull(3));
        put(&base, "ships/Ship_A/model.glb", small_model(false));
        put_json(&base, "ships/Ship_A/ship.json", new_ship(json!({})));
        put(&base, "ships/Ship_G/model.glb", small_model(false));
        put_json(&base, "ships/Ship_G/geometry.json", hull(5));
        put_json(&base, "ships/Ship_G/ship.json", new_ship(json!({})));
        let extends = |p: &str| json!({"extends": p});
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        put_json(&mod_dir, "ships/Base_C/ship.json", extends("Base_P"));
        put_json(&mod_dir, "ships/Base_D/ship.json", extends("Base_C"));
        put_json(&mod_dir, "ships/Base_Own/ship.json", extends("Base_P"));
        put_json(&mod_dir, "ships/Base_Own/geometry.json", hull(2));
        put_json(&mod_dir, "ships/Base_Key/ship.json", json!({"extends": "Base_P", "geometry": "Base_Other"}));
        put_json(&mod_dir, "ships/Ship_Copy/ship.json", extends("Ship_A"));
        put_json(&mod_dir, "ships/Ship_Own/ship.json", extends("Ship_A"));
        put(&mod_dir, "ships/Ship_Own/model.glb", small_model(true));
        // a file of its own wins over a key the parent got this way, in the middle of a chain too
        put_json(&mod_dir, "ships/Base_DOwn/ship.json", extends("Base_C"));
        put_json(&mod_dir, "ships/Base_DOwn/geometry.json", hull(4));
        put_json(&mod_dir, "ships/Ship_Mk2/ship.json", extends("Ship_Copy"));
        put(&mod_dir, "ships/Ship_Mk2/model.glb", small_model(true));
        // a class of the mod laid before (by name) a parent whose geometry.json extends another still sees that file
        put_json(&mod_dir, "ships/Base_Q/ship.json", extends("Base_P"));
        put_json(&mod_dir, "ships/Base_Q/geometry.json", extends("Base_P"));
        put_json(&mod_dir, "ships/Base_A2/ship.json", extends("Base_Q"));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        for id in ["Base_C", "Base_D", "Base_Own", "Base_Key", "Ship_Copy", "Ship_Own", "Base_DOwn", "Ship_Mk2", "Base_A2"] {
            assert!(found.iter().all(|f| f.file != format!("ships/{id}/ship.json")), "{id}: {all}");
        }

        crate::authoring::overlay_into(&base, std::slice::from_ref(&mod_dir), &root).unwrap();
        let ship = |id: &str| crate::data::try_json(&root.join(format!("ships/{id}/ship.json"))).unwrap();
        let width = |r: &Path, id: &str, v: &Value| crate::authoring::class_geometry(r, id, v).unwrap().layers[0].aabb[1][0];
        for (id, key, w) in [("Base_C", "Base_P", 1.0), ("Base_D", "Base_P", 1.0), ("Base_Key", "Base_Other", 3.0)] {
            assert_eq!(ship(id)["geometry"], key, "{id}");
            assert!(ship(id).get("model").is_none(), "{id}: the parent has no model.glb");
            assert_eq!(width(&root, id, &ship(id)), w, "{id}");
            crate::data::try_load_class_without_weapons(&root, id).unwrap();
        }
        assert!(ship("Base_Own").get("geometry").is_none(), "a geometry.json of its own");
        assert_eq!(width(&root, "Base_Own", &ship("Base_Own")), 2.0);
        assert!(ship("Base_DOwn").get("geometry").is_none(), "its own geometry.json, not the key Base_C got");
        assert_eq!(width(&root, "Base_DOwn", &ship("Base_DOwn")), 4.0);
        assert!(ship("Base_Q").get("geometry").is_none());
        assert_eq!((&ship("Base_A2")["geometry"], width(&root, "Base_A2", &ship("Base_A2"))), (&json!("Base_Q"), 1.0));
        // unsaved values that still have `extends` answer as the overlay does; `authoring::extend` writes what the overlay writes
        assert_eq!(width(&base, "Base_C", &extends("Base_P")), 1.0);
        assert_eq!(width(&root, "Base_E", &extends("Base_D")), 1.0, "through the chain");
        assert_eq!(width(&root, "Base_Own", &extends("Base_P")), 2.0);
        assert_eq!(crate::authoring::extend(&base, "ships/Base_C/ship.json", ship("Base_P"), &extends("Base_P")).unwrap().0, ship("Base_C"));
        // a model of its parent's: the model key, and the layers of that model; a model of its own: no key
        assert_eq!(ship("Ship_Copy")["model"], "Ship_A");
        assert!(ship("Ship_Copy").get("geometry").is_none(), "the parent derives from its model, so does the copy");
        assert_eq!(crate::authoring::class_models(&root, "Ship_Copy", &ship("Ship_Copy")).points, "ships/Ship_A/model.glb");
        assert_eq!(crate::authoring::class_models(&base, "Ship_Copy", &extends("Ship_A")).drawn, "ships/Ship_A/model.glb");
        assert!(ship("Ship_Own").get("model").is_none() && ship("Ship_Own").get("geometry").is_none());
        assert!(ship("Ship_Mk2").get("model").is_none(), "its own model.glb, not the key Ship_Copy got");
        assert_eq!(crate::authoring::class_models(&root, "Ship_Mk2", &ship("Ship_Mk2")).drawn, "ships/Ship_Mk2/model.glb");
        // a class that names a scene of its own keeps it: no model, and no geometry, of its parent's
        let laid = |p: &Value, d: Value| crate::authoring::extend(&root, "ships/Base_S/ship.json", p.clone(), &d).unwrap().0;
        let scenic = laid(&ship("Ship_Copy"), json!({"extends": "Ship_Copy", "scene": "Fort"}));
        assert!(scenic.get("model").is_none() && scenic.get("geometry").is_none(), "{scenic}");
        // the same model named or inherited reads the same layers; `unset` of the model drops the parent's geometry with it
        assert_eq!(laid(&ship("Ship_G"), extends("Ship_G"))["geometry"], "Ship_G");
        assert_eq!(laid(&ship("Ship_G"), json!({"extends": "Ship_G", "model": "Ship_G"}))["geometry"], "Ship_G");
        let unset = laid(&ship("Ship_G"), json!({"extends": "Ship_G", "unset": ["/model"]}));
        assert!(unset.get("model").is_none() && unset.get("geometry").is_none(), "{unset}");
        crate::data::try_load_class_without_weapons(&root, "Ship_Copy").unwrap();
        // `unset` drops an inherited key: the class reads its own folder again
        assert!(crate::authoring::class_geometry(&root, "Base_F", &json!({"extends": "Base_Key", "unset": ["/geometry"]})).is_err(), "nothing of its own");
        for dir in [base, mod_dir, root] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// A class's kind keys win over its name (#927): a key against what the name says is a warning; a free name is what they are for.
    #[test]
    fn kind_keys_against_the_name_rule_are_warned_and_decide_the_owner() {
        let mod_dir = scratch("kind");
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        put_json(&mod_dir, "ships/Asteroid_X_Armed/ship.json", new_ship(json!({"kind": "other", "armed": true})));
        put_json(&mod_dir, "ships/Fort/ship.json", new_ship(json!({"kind": "base", "takes_owner": true, "armed": true})));
        put_json(
            &mod_dir,
            "maps/m1/map.json",
            json!({"players": [{"name": "A"}], "objects": [{"type": "Fort", "id": 1, "player": 4}, {"type": "Fort_Old", "id": 2, "player": 4}]}),
        );
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        let rock = "ships/Asteroid_X_Armed/ship.json";
        assert!(has(&found, Level::Warning, rock, "kind", "reads as \"asteroid\""), "{all}");
        assert!(!has(&found, Level::Warning, rock, "armed", ""), "the key agrees with the name: {all}");
        assert!(found.iter().all(|f| f.file != "ships/Fort/ship.json" || f.pointer != "/kind"), "a free name says nothing: {all}");
        assert!(has(&found, Level::Error, "maps/m1/map.json", "objects[0].player", "owner 4"), "Fort takes an owner by its key: {all}");
        assert!(found.iter().all(|f| f.pointer != "/objects/1/player"), "a type with no class and a plain name takes none: {all}");
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn with_assets_mines_bases_and_ship_names_are_looked_up() {
        let (base, mod_dir) = (scratch("mines-base"), scratch("mines-mod"));
        put_json(&base, "data/weapons/bullets.json", json!({"Bullet_StarMine_Test": bullet()}));
        put_json(&base, "data/weapons/guns.json", json!({}));
        put_json(&base, "menu/strings.json", json!({"IDS_KNOWN": "Known"}));
        put_json(&base, "ships/Base_Armed/ship.json", new_ship(json!({"guns": {"M": {"gun": "G", "arc_deg": 90, "pos": [0, 0, 0], "rot": [0, 0, 0]}}})));
        put_json(&base, "ships/Base_Bare/ship.json", new_ship(json!({})));
        put_json(&mod_dir, "ships/Ship_Named/ship.json", new_ship(json!({"display_name": "IDS_UNKNOWN"})));
        put_json(&mod_dir, "ships/Ship_Known/ship.json", new_ship(json!({"display_name": "IDS_KNOWN"})));
        put_json(
            &mod_dir,
            "maps/field/map.json",
            json!({"mines": [{"type": "Bullet_StarMine_Tset", "id": 1}, {"type": "Bullet_StarMine_Test", "id": 2}],
                "objects": [{"type": "Base_Armed", "id": 3}, {"type": "Base_Bare", "id": 4}, {"type": "Base_None", "id": 5}, {"type": "Base_Armed"}, {"type": "Base_armed", "id": 6}]}),
        );
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        let map = "maps/field/map.json";
        let mine = found.iter().find(|f| f.pointer == "/mines/0/type").unwrap_or_else(|| panic!("{all}"));
        assert!(mine.level == Level::Error && mine.suggestion.as_deref() == Some("Bullet_StarMine_Test"), "{mine:?}");
        assert!(found.iter().all(|f| f.pointer != "/mines/1/type"), "{all}");
        assert!(found.iter().all(|f| !(f.file == map && f.pointer.starts_with("/objects/0"))), "an armed base with an id is fine: {all}");
        assert!(has(&found, Level::Warning, map, "objects[1].type", "has no `guns`"), "{all}");
        assert!(has(&found, Level::Warning, map, "objects[2].type", "no ship class"), "{all}");
        assert!(has(&found, Level::Warning, map, "objects[3]", "no `id`"), "{all}");
        // only the case differs from `Base_Armed`: no class on a case-sensitive file system, so flagged on every platform
        assert!(has(&found, Level::Warning, map, "objects[4].type", "exact case"), "{all}");
        assert!(has(&found, Level::Warning, "ships/Ship_Named/ship.json", "display_name", "'IDS_UNKNOWN' has no text"), "{all}");
        assert!(has(&found, Level::Warning, "ships/Ship_Named/ship.json", "display_name", "\"Named\""), "the name shown instead: {all}");
        assert!(found.iter().all(|f| f.file != "ships/Ship_Known/ship.json" || f.pointer != "/display_name"), "{all}");
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_finding_carries_a_json_pointer_that_names_keys_holding_dots_slashes_and_digits() {
        let mod_dir = scratch("pointer-mod");
        put_json(&mod_dir, "mod.json", json!({"id": "m"}));
        put_json(&mod_dir, "ships/Ship_P/ship.json", json!({"guns": {"Mount.1/a": {"arc_dge": 9}}, "sections": {"7": {"layr": "A"}}}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let f = found.iter().find(|f| f.path.ends_with(".arc_dge")).unwrap_or_else(|| panic!("{found:#?}"));
        assert_eq!((f.path.as_str(), f.pointer.as_str()), ("guns.Mount.1/a.arc_dge", "/guns/Mount.1~1a/arc_dge"), "the dotted path is ambiguous, the pointer is not");
        assert_eq!(f.suggestion.as_deref(), Some("arc_deg"));
        let ship: Value = serde_json::from_str(&std::fs::read_to_string(mod_dir.join("ships/Ship_P/ship.json")).unwrap()).unwrap();
        assert!(ship.pointer(&f.pointer).is_some(), "the pointer finds the key in the file");
        let g = found.iter().find(|f| f.path.ends_with(".layr")).unwrap();
        assert_eq!(g.pointer, "/sections/7/layr", "a key made of digits stays a key");
        assert!(ship.pointer(&g.pointer).is_some());
        // the library form: the same warnings for any document and schema
        let schema = &crate::authoring::schemas()[0].1;
        let direct = unknown_key_findings(schema, &json!({"sigth": 1}), "ships/S/ship.json");
        assert_eq!((direct[0].pointer.as_str(), direct[0].suggestion.as_deref(), direct[0].file.as_str()), ("/sigth", Some("sight"), "ships/S/ship.json"));
        // --check-mod --json prints the field
        assert!(serde_json::to_value(&direct[0]).unwrap()["pointer"] == "/sigth");
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn repeated_world_object_ids_and_disagreeing_nebulae_are_warnings_in_the_mods_files() {
        let mod_dir = scratch("ids-nebulae");
        // a map with no rules at all: repeated ids are still found
        put_json(&mod_dir, "maps/bare/map.json", json!({"objects": [{"id": 3, "type": "Rock"}, {"id": 3, "type": "Isle"}], "mines": [{"id": 3, "type": "M"}]}));
        let tri = json!([[0, 0], [10, 0], [10, 10]]);
        put_json(
            &mod_dir,
            "maps/storm/map.json",
            json!({"ships": [{"id": 1, "type": "S"}], "objects": [{"id": 1, "type": "Rock"}], "nebulae": [{"name": "Cloud", "polygon": tri}, {"name": "Orphan", "polygon": tri}]}),
        );
        put_json(
            &mod_dir,
            "maps/storm/mission.json",
            json!({"players": ["P"], "ships": [], "rules": [], "volumes": {"Cloud": [[0, 0], [10, 0], [10, 12]]},
                   "environment": {"nebulae": [{"New Nebula Name": "Cloud", "Polygon Name": "Cloud"}]}}),
        );
        put_json(&mod_dir, "maps/storm/media.json", json!({}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        for (file, path, needle) in [
            ("maps/bare/map.json", "objects[1].id", "id 3 is also used by map.json /objects/0"),
            ("maps/bare/map.json", "mines[0].id", "id 3 is also used by map.json /objects/0"),
            ("maps/storm/map.json", "ships[0].id", "id 1 is also used by map.json /objects/0"),
            ("maps/storm/map.json", "nebulae[1].name", "nebula 'Orphan' has no record"),
            ("maps/storm/mission.json", "volumes.Cloud", "differs from the polygon of nebula 'Cloud' (map.json /nebulae/0/polygon)"),
        ] {
            assert!(has(&found, Level::Warning, file, path, needle), "missing {file} {path} {needle:?} in\n{all}");
        }
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    /// A loader message names the file inside the scratch overlay or the mod; the check shows the mod-relative name, on
    /// every platform (on Windows the folder ends in `\`, and the scratch folder's name changes on every check).
    #[test]
    fn loader_messages_name_files_relative_to_the_mod_not_the_scratch_overlay() {
        let (root, dir) = (std::env::temp_dir().join("procyon-check-mod-1-2").join("overlay"), std::env::temp_dir().join("my_mod"));
        let c = Checker { dir: &dir, root: root.clone(), base: None, have_base: false, out: vec![], unchecked: 0, deps: vec![], spellings: Default::default() };
        let parent = root.join("ships/Ship_Nowhere/ship.json");
        assert_eq!(c.tidy(&format!("extends unknown 'Ship_Nowhere' (no {})", parent.display())), "extends unknown 'Ship_Nowhere' (no ships/Ship_Nowhere/ship.json)");
        assert_eq!(c.tidy(&format!("{}: bad", dir.join("ships/A/ship.json").display())), "ships/A/ship.json: bad");
    }

    /// Format 1 (OpenProcyon-editor#28): a misspelt key of `mission.json`, `script.json`, `media.json`, `data/collision.json` or
    /// `data/docks.json` is a warning with the nearest known key, and a per-file `format` is a warning of its own (the mod's
    /// `mod.json` `format` is the only version); the file still loads.
    #[test]
    fn map_files_and_scenery_tables_warn_about_unknown_keys_and_a_per_file_format() {
        let mod_dir = scratch("format1");
        let rule = json!({"name": "R", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "OP Wait", "Seconds": 1}]});
        put_json(&mod_dir, "maps/m1/map.json", json!({"world_half": 100}));
        put_json(&mod_dir, "maps/m1/mission.json", json!({"format": 1, "players": ["P"], "rulez": [], "rules": [rule], "source": "x"}));
        put_json(&mod_dir, "maps/m1/media.json", json!({"format": 1, "mesages": {}}));
        put_json(&mod_dir, "maps/s1/map.json", json!({"world_half": 100}));
        put_json(&mod_dir, "maps/s1/script.json", json!({"rules": [], "victroy": "script"}));
        put_json(&mod_dir, "data/collision.json", json!({"$schema": "x", "Isle": {"min": [0, 0, 0], "max": [1, 1, 1], "vertex": []}}));
        put_json(&mod_dir, "data/docks.json", json!({"Isle": {"points": [{"label": "Dock_Point", "pos": [0, 0, 0], "yaw": 0, "lyer": "L"}], "tender": false}}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join(
            "
",
        );
        for (file, path, needle) in [
            ("maps/m1/mission.json", "format", "here is not read: a mod has one version, `format` in mod.json"),
            ("maps/m1/mission.json", "rulez", "unknown key 'rulez'"),
            ("maps/m1/mission.json", "source", "unknown key 'source'"),
            ("maps/m1/media.json", "format", "here is not read"),
            ("maps/m1/media.json", "mesages", "did you mean 'messages'"),
            ("maps/s1/script.json", "victroy", "did you mean 'victory'"),
            ("data/collision.json", "Isle.vertex", "unknown key 'vertex'"),
            ("data/docks.json", "Isle.points[0].lyer", "did you mean 'layer'"),
        ] {
            assert!(
                has(&found, Level::Warning, file, path, needle),
                "{file} {path} {needle}:
{all}"
            );
        }
        assert!(!all.contains("unknown key 'format'") && !all.contains("'$schema'"), "{all}");
        assert!(
            !found.iter().any(|f| f.level == Level::Error && f.file.ends_with("mission.json")),
            "a per-file format does not stop the mission:
{all}"
        );
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    /// #677: a map.json the loader reads silently (an unknown key; a string where a list is expected) is told to the modder.
    #[test]
    fn a_map_json_with_an_unknown_key_or_a_value_of_the_wrong_type_is_reported_with_file_and_field() {
        let mod_dir = scratch("badmap");
        put_json(&mod_dir, "maps/oops/map.json", json!({"objectz": [], "objects": "oops", "world_half": "wide", "extends": "no_such_map"}));
        // a campaign map, so the skirmish lobby does not list it and its lack of players is no problem (#939)
        put_json(&mod_dir, "maps/fine/map.json", json!({"campaign": true, "world_half": 100, "objects": [{"type": "Rock", "scene": "Rock", "pos": [0, 0, 0]}]}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        assert!(has(&found, Level::Warning, "maps/oops/map.json", "objectz", "unknown key 'objectz'"), "{all}");
        assert!(has(&found, Level::Error, "maps/oops/map.json", "objects", "is not array"), "{all}");
        assert!(has(&found, Level::Error, "maps/oops/map.json", "world_half", "is not number"), "{all}");
        assert!(!all.contains("maps/fine/map.json"), "a good map is left alone:\n{all}");
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn without_assets_the_mods_own_files_are_checked_and_what_needs_the_game_is_one_notice() {
        let (dir, mod_dir) = (scratch("noassets"), scratch("noassets-mod"));
        put_json(
            &mod_dir,
            "mod.json",
            json!({"id": "m", "name": 5, "default": "yes", "game_version": "99.0.0", "format": 2, "requires": ["ghost"], "missions": ["m1", "nope"], "colour": "red"}),
        );
        // extends a retail ship (cannot be merged here), a ship with typos, a file that is not JSON
        put_json(&mod_dir, "ships/Ship_X/ship.json", json!({"extends": "Ship_Retail", "points": 100}));
        put_json(&mod_dir, "ships/Ship_Y/ship.json", json!({"sigth": 1, "sections": {"Hull": {"layr": "A"}}, "tow": {"tower": [0, 0, 0], "tow": 1}, "engines": [{"lable": "E"}]}));
        put(&mod_dir, "ships/Ship_Z/ship.json", "not json");
        put_json(&mod_dir, "data/weapons/guns.json", json!({"$schema": "x", "Gun_A": {"Muzzlespeed": 2, "MuzzleSpeed": 1}}));
        put_json(&mod_dir, "data/weapons/bullets.json", json!({"B": {"liftime": 1}}));
        put_json(&mod_dir, "data/crew_nodes.json", json!({"Town": [{"name": "Crew_Walk_A_0", "pos": [0, 0, 0], "pso": 1}]}));
        put_json(&mod_dir, "data/lights.json", json!({"Town": [{"pos": [0, 0, 5], "colour": [1, 1, 1]}], "Pier": [{"pos": [0, 0, 0], "range": -2}]}));
        let rule = |n: &str| json!({"name": n, "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "OP Wait", "Seconds": 1}]});
        put_json(
            &mod_dir,
            "maps/m1/mission.json",
            json!({"players": ["P"], "ships": [{"id": 1, "type": "Anything", "group": "P", "pos": [5000, 0, 0]}], "groups": {"Spare": [1]}, "rules": [rule("Twice"), rule("Twice")]}),
        );
        put_json(&mod_dir, "maps/m1/map.json", json!({"world_half": 100, "objects": [{"type": "Rock", "scene": "Rock", "pos": [0, -300, 0]}]}));
        put_json(&mod_dir, "maps/m1/media.json", json!({}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let all = lines(&found).join("\n");
        for (level, file, path, needle) in [
            (Level::Error, "mod.json", "name", "not a string"),
            (Level::Error, "mod.json", "default", "not true or false"),
            (Level::Warning, "mod.json", "game_version", "asks for OpenProcyon 99.0.0 or newer"),
            (Level::Warning, "mod.json", "format", "mod format 2"),
            (Level::Warning, "mod.json", "requires", "\"ghost\", which is not installed"),
            (Level::Warning, "mod.json", "missions", "'nope' has no maps/nope/mission.json"),
            (Level::Warning, "mod.json", "colour", "unknown key 'colour'"),
            (Level::Warning, "ships/Ship_Y/ship.json", "sigth", "unknown key 'sigth'"),
            (Level::Warning, "ships/Ship_Y/ship.json", "sections.Hull.layr", "unknown key 'layr'"),
            (Level::Warning, "ships/Ship_Y/ship.json", "tow.tow", "unknown key 'tow'"),
            (Level::Warning, "ships/Ship_Y/ship.json", "engines[0].lable", "unknown key 'lable'"),
            (Level::Warning, "data/weapons/guns.json", "Gun_A.Muzzlespeed", "unknown key 'Muzzlespeed'"),
            (Level::Warning, "data/weapons/bullets.json", "B.liftime", "unknown key 'liftime'"),
            (Level::Warning, "data/crew_nodes.json", "Town[0].pso", "unknown key 'pso'"),
            (Level::Warning, "data/lights.json", "Town[0].colour", "unknown key 'colour'"),
            (Level::Error, "data/lights.json", "", "\"Pier\"[0]: color, lumens, range, radius, flicker and view cannot be negative"),
            (Level::Error, "ships/Ship_Z/ship.json", "", "expected"),
            (Level::Warning, "maps/m1/mission.json", "", "another rule has the same name"),
            (Level::Warning, "maps/m1/mission.json", "groups.Spare", "group 'Spare' is defined but no rule uses it"),
            (Level::Warning, "maps/m1/mission.json", "ships[0].pos", "outside world_half 100"),
            (Level::Warning, "maps/m1/map.json", "objects[0].pos", "Rock is at"),
        ] {
            assert!(has(&found, level, file, path, needle), "missing {level:?} {file} {path} {needle:?} in\n{all}");
        }
        let pointer = |path: &str| found.iter().find(|f| f.path == path).unwrap().pointer.clone();
        assert_eq!(
            [pointer("sections.Hull.layr"), pointer("engines[0].lable"), pointer("Town[0].pso"), pointer("ships[0].pos"), pointer("objects[0].pos"), pointer("groups.Spare")],
            ["/sections/Hull/layr", "/engines/0/lable", "/Town/0/pso", "/ships/0/pos", "/objects/0/pos", "/groups/Spare"]
        );
        let hint = |path: &str| found.iter().find(|f| f.path == path).unwrap().suggestion.clone();
        assert_eq!((hint("sigth").as_deref(), hint("sections.Hull.layr").as_deref(), hint("Gun_A.Muzzlespeed").as_deref()), (Some("sight"), Some("layer"), Some("MuzzleSpeed")));
        assert!(!all.contains("/tmp") && !all.contains("(source"), "paths in messages are the mod's own: {all}");
        // the retail-extending ship is not an error without the game's files; neither are ships, sounds and models
        assert!(!all.contains("Ship_X"), "{all}");
        assert!(!all.contains("does not exist"), "{all}");
        let notices: Vec<_> = found.iter().filter(|f| f.message.contains("no imported assets")).collect();
        assert_eq!(notices.len(), 1, "{all}");
        assert!(notices[0].message.contains("1 file(s) that extend a retail file"), "{}", notices[0].message);
        assert_eq!(found.last().unwrap().message, notices[0].message, "the notice comes last");
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_required_mod_that_is_installed_is_laid_under_the_mod() {
        let (dep, mod_dir) = (scratch("dep"), scratch("dep-mod"));
        put_json(&dep, "mod.json", json!({"id": "base-pack"}));
        put_json(&dep, "ships/Ship_Base/ship.json", json!({"core_hp": 10, "points": 5}));
        put_json(&mod_dir, "mod.json", json!({"id": "m", "requires": ["base-pack"]}));
        put_json(&mod_dir, "ships/Ship_Child/ship.json", json!({"extends": "Ship_Base", "points": 100}));
        let installed = [Installed { id: "base-pack".into(), dir: dep.clone(), enabled: false, ..Installed::default() }];
        let found = check_mod_with(&mod_dir, None, &installed);
        assert!(!found.iter().any(|f| f.level == Level::Error || f.file == "mod.json"), "{:?}", lines(&found));
        let alone = check_mod_with(&mod_dir, None, &[]);
        assert!(has(&alone, Level::Warning, "mod.json", "requires", "base-pack"), "{:?}", lines(&alone));
        std::fs::remove_dir_all(dep).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_new_weapon_entry_reports_every_missing_field_at_its_own_place_and_a_change_of_a_retail_entry_is_fine() {
        let (base, mod_dir) = (scratch("weapons-base"), scratch("weapons-mod"));
        put_json(&base, "data/weapons/guns.json", json!({"Gun": gun()}));
        put_json(&base, "data/weapons/bullets.json", json!({"B": bullet()}));
        put(&base, "ships/readme.txt", "x");
        let mut bad_type = gun();
        bad_type["MuzzleSpeed"] = json!("fast");
        put_json(
            &mod_dir,
            "data/weapons/guns.json",
            json!({"Gun": {"MuzzleSpeed": 5}, "Gun_Scratch": {"BulletTypeName_Primary": "B", "visual": {"base": "a"}}, "Gun_Bad": bad_type, "Gun_Ok": gun(),
                "Gun_Child": {"extends": "Gun_Ok", "MuzzleSpeed": 7, "set": {"/visual/pivot/0": 1}}, "Gun_Lost": {"extends": "Gun_Okk"}}),
        );
        put_json(&mod_dir, "data/weapons/bullets.json", json!({"B": {"lifetime": 2}, "B_New": {"lifetime": 1, "hit_fx": "H"}}));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        let guns = "data/weapons/guns.json";
        let errors = |file: &str| found.iter().filter(|f| f.level == Level::Error && f.file == file).collect::<Vec<_>>();
        // every missing field of the new gun at once, with a pointer to it (and nothing for the entries that are fine)
        let scratch_errors: Vec<_> = errors(guns).into_iter().filter(|f| f.pointer.starts_with("/Gun_Scratch")).collect();
        let pointers: Vec<&str> = scratch_errors.iter().map(|f| f.pointer.as_str()).collect();
        for want in
            ["/Gun_Scratch/MuzzleSpeed", "/Gun_Scratch/HorizontalRotationSpeed", "/Gun_Scratch/visual/pivot", "/Gun_Scratch/visual/muzzles", "/Gun_Scratch/VerticalMaxAngle"]
        {
            assert!(pointers.contains(&want), "{want} missing from {pointers:?}\n{all}");
        }
        assert_eq!(scratch_errors.len(), 17, "the 15 top-level fields it lacks and the 2 inside `visual`: {pointers:?}");
        assert!(has(&found, Level::Error, guns, "Gun_Scratch.visual.pivot", "`visual.pivot`"), "{all}");
        assert!(errors(guns).iter().all(|f| !f.pointer.starts_with("/Gun/") && f.pointer != "/Gun_Ok" && !f.pointer.starts_with("/Gun_Ok/")), "{all}");
        // a field of the wrong type is the loader's error, at its entry
        assert!(has(&found, Level::Error, guns, "Gun_Bad", "invalid type: string \"fast\""), "{all}");
        // bullets: a new entry lacks impact_vol, impact_max, impact_snd, damage; the change to the retail `B` is fine
        let bullets = "data/weapons/bullets.json";
        let mut got: Vec<&str> = errors(bullets).iter().map(|f| f.pointer.as_str()).collect();
        got.sort();
        assert_eq!(got, ["/B_New/damage", "/B_New/impact_max", "/B_New/impact_snd", "/B_New/impact_vol"], "{all}");
        // an entry that extends another is checked whole; an unknown parent is an error at its `extends`, with the nearest entry
        assert!(found.iter().all(|f| !f.pointer.starts_with("/Gun_Child")), "{all}");
        let lost = found.iter().find(|f| f.pointer == "/Gun_Lost/extends").unwrap_or_else(|| panic!("{all}"));
        assert!(lost.level == Level::Error && lost.message.contains("extends unknown entry 'Gun_Okk'") && lost.suggestion.as_deref() == Some("Gun_Ok"), "{lost:?}");
        assert_eq!(found.iter().filter(|f| f.pointer.starts_with("/Gun_Lost")).count(), 1, "{all}");
        // no finding is filed under the bare directory any more
        assert!(found.iter().all(|f| f.file != "data/weapons"), "{all}");
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn with_assets_names_are_checked_against_the_model_the_weapons_and_the_folders() {
        let (base, mod_dir) = (scratch("assets"), scratch("assets-mod"));
        put_json(&base, "data/weapons/guns.json", json!({"Gun": gun()}));
        put_json(&base, "data/weapons/bullets.json", json!({"B": bullet()}));
        put(&base, "sound/ship/real.ogg", "x");
        put(&base, "fx/Real.json", "x");
        put(&base, "ships/readme.txt", "x");
        put(&base, "models/scenery/Island.glb", "x");
        put(&mod_dir, "ships/Ship_M/model.glb", small_model(true));
        put_json(
            &mod_dir,
            "ships/Ship_M/ship.json",
            new_ship(json!({
                "explosion_fx": "Nofx", "engine_snd": ["real", "gone"],
                "guns": {"Turret_1": {"gun": "Gun", "arc_deg": 60}, "Mount_B": {"gun": "Gunn", "arc_deg": 60}, "Free": {"gun": "Gun", "arc_deg": 1, "pos": [0, 0, 0], "rot": [0, 0, 0], "parent_layer": "Nowhere"}}
            })),
        );
        put_json(
            &mod_dir,
            "ships/Ship_S/ship.json",
            new_ship(
                json!({"sections": {"Deck": {"layer": "Hulll", "material": "Wood", "hp": 1, "core_pct": 1, "vital_ship": true, "vital_speed": false, "vital_turn": false, "adjacent": ["Hull", "Ghost"]}}}),
            ),
        );
        put(&mod_dir, "ships/Ship_S/model.glb", small_model(false));
        put(&mod_dir, "ships/Ship_Ok/model.glb", small_model(false));
        put_json(&base, "data/boarding.json", json!({"Ship_Listed": {"points": [[0, 0, 0]]}}));
        put(&mod_dir, "ships/Ship_Listed/model.glb", small_model(false));
        put_json(&mod_dir, "ships/Ship_Listed/ship.json", new_ship(json!({"boarding": [[1, 2, 3]]})));
        // A new base: no model or geometry of its own; its layers are the scenery model's that its `scene` names.
        put(&mod_dir, "models/bases/Fort.glb", small_model(false));
        put_json(
            &mod_dir,
            "ships/Base_New/ship.json",
            new_ship(
                json!({"scene": "Fort", "sections": {"Deck": {"layer": "Hulll", "material": "Stone", "hp": 1, "core_pct": 1, "vital_ship": true, "vital_speed": false, "vital_turn": false}}}),
            ),
        );
        put_json(&mod_dir, "ships/Ship_Ok/ship.json", new_ship(json!({})));
        put(&mod_dir, "ships/Ship_Bad/model.glb", small_model(false));
        put_json(&mod_dir, "ships/Ship_Bad/ship.json", new_ship(json!({"core_hp": "lots"})));
        put_json(
            &mod_dir,
            "data/weapons/guns.json",
            json!({"Gun_New": {"BulletTypeName_Primary": "Bb", "MuzzleFlashEffect": "Nope", "SoundName": "real", "MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 1, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "visual": {"pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1, "VerticalMinAngle": 0, "VerticalMaxAngle": 1}}),
        );
        put_json(
            &mod_dir,
            "data/weapons/bullets.json",
            json!({"B2": {"hit_fx": "Real", "impact_snd": {"Wood": ["real", "lost"]}, "lifetime": 1, "impact_vol": 1, "impact_max": 1, "damage": {"Wood": [1, 2, 0, 0, 0]}}}),
        );
        put_json(&mod_dir, "maps/m1/mission.json", json!({"players": ["P"], "ships": [{"id": 1, "type": "Ship_Ghost", "group": "P", "pos": [0, 0, 0]}], "rules": []}));
        put_json(&mod_dir, "maps/m1/map.json", json!({"objects": [{"type": "Island", "scene": "Island", "pos": [0, 0, 0]}, {"type": "Isle", "scene": "Isel", "pos": [0, 0, 0]}]}));
        put_json(&mod_dir, "maps/m1/media.json", json!({}));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        let m = "ships/Ship_M/ship.json";
        for (level, file, path, needle) in [
            (Level::Warning, m, "explosion_fx", "'Nofx' is not a effect"),
            (Level::Warning, m, "engine_snd[1]", "'gone' is not a sound"),
            (Level::Warning, m, "guns.Turret_1", "only because its name contains"),
            (Level::Error, m, "guns.Mount_B", "no hardpoint node named 'Mount_B' (the node 'Mount_B_aft' only contains the name"),
            (Level::Error, m, "guns.Mount_B.gun", "gun 'Gunn' is not in data/weapons/guns.json (did you mean 'Gun'?)"),
            (Level::Warning, m, "guns.Free.parent_layer", "'Nowhere' is the layer of no section"),
            (Level::Warning, "ships/Ship_M/model.glb", "HullDamage_Two", "is a damaged variant of 'Hull_Two'"),
            (Level::Error, "ships/Ship_S/ship.json", "sections.Deck.layer", "layer 'Hulll' is not a layer of the model ships/Ship_S/model.glb"),
            (Level::Warning, "ships/Ship_S/ship.json", "sections.Deck.adjacent[1]", "'Ghost' is the layer of no section"),
            (Level::Warning, "ships/Ship_Listed/ship.json", "boarding", "data/boarding.json lists this type"),
            (Level::Error, "ships/Base_New/ship.json", "sections.Deck.layer", "layer 'Hulll' is not a layer of the model models/bases/Fort.glb"),
            (Level::Error, "ships/Ship_Bad/ship.json", "", "the game cannot load this ship"),
            (Level::Error, "data/weapons/guns.json", "Gun_New.BulletTypeName_Primary", "bullet 'Bb' is not in data/weapons/bullets.json"),
            (Level::Warning, "data/weapons/guns.json", "Gun_New.MuzzleFlashEffect", "'Nope' is not a effect"),
            (Level::Warning, "data/weapons/bullets.json", "B2.impact_snd.Wood[1]", "'lost' is not a sound"),
            (Level::Error, "maps/m1/mission.json", "ships[0].type", "ship class 'Ship_Ghost' does not exist"),
            (Level::Warning, "maps/m1/map.json", "objects[1].scene", "the scenery model 'Isel.glb' is not under models/"),
        ] {
            assert!(has(&found, level, file, path, needle), "missing {level:?} {file} {path} {needle:?} in\n{all}");
        }
        assert!(!all.contains("Ship_Ok"), "a ship that loads has no findings: {all}");
        assert!(!all.contains("no imported assets"), "{all}");
        assert!(!all.contains("'real'") && !all.contains("'Real'"), "names that exist are fine: {all}");
        assert!(!all.contains("'Island.glb'"), "{all}");
        let ship_m_errors = found.iter().filter(|f| f.level == Level::Error && f.file == m && f.message.contains("cannot load")).count();
        assert_eq!(ship_m_errors, 0, "the loader is asked only about a ship the other checks found no error in");
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    /// A base with `maps/m1`: an error (a ship class nobody has) and a warning (a scenery model that is not there).
    fn base_with_a_map(tag: &str) -> PathBuf {
        let base = scratch(tag);
        put(&base, "ships/readme.txt", "x");
        put(&base, "models/scenery/Island.glb", "x");
        put(&base, "sound/ship/real.ogg", "x");
        put_json(&base, "maps/m1/mission.json", json!({"players": ["P"], "ships": [{"id": 1, "type": "Ship_Ghost", "group": "P", "pos": [0, 0, 0]}], "rules": []}));
        put_json(&base, "maps/m1/map.json", json!({"objects": [{"type": "Isle", "scene": "Isel", "pos": [0, 0, 0]}]}));
        put_json(&base, "maps/m1/media.json", json!({}));
        base
    }

    #[test]
    fn warnings_the_base_game_has_for_the_same_map_are_inherited_and_its_errors_and_the_mods_own_warnings_are_not() {
        let (base, mod_dir) = (base_with_a_map("inherit"), scratch("inherit-mod"));
        // the mod keeps the retail object and adds one more scenery model that is not there
        put_json(&mod_dir, "maps/m1/map.json", json!({"objects": [{"type": "Isle", "scene": "Isel", "pos": [0, 0, 0]}, {"type": "Rock", "scene": "Rok", "pos": [5, 5, 0]}]}));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        let map = "maps/m1/map.json";
        let at = |file: &str, needle: &str| found.iter().filter(|f| f.file == file && f.message.contains(needle)).collect::<Vec<_>>();
        let retail = at(map, "'Isel.glb'");
        assert_eq!(retail.len(), 1, "{all}");
        assert!(retail[0].inherited, "the retail warning is the base game's: {all}");
        let own = at(map, "'Rok.glb'");
        assert_eq!(own.len(), 1, "{all}");
        assert!(!own[0].inherited, "the mod's own warning is its own: {all}");
        let ghost = at("maps/m1/mission.json", "'Ship_Ghost'");
        assert!(ghost.iter().all(|f| f.level == Level::Error && !f.inherited) && !ghost.is_empty(), "errors always stay the mod's: {all}");
        assert!(found.iter().filter(|f| f.inherited).all(|f| f.level == Level::Warning), "{all}");
        // without a base nothing is inherited
        let alone = check_mod_with(&mod_dir, None, &[]);
        assert!(alone.iter().all(|f| !f.inherited), "{:?}", lines(&alone));
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn rule_warnings_match_by_rule_field_and_message_not_by_index_and_a_repeat_is_the_mods() {
        let rule_warning = |idx: usize, msg: &str| {
            let mut f = Finding::new(Level::Warning, "\"Spawn\"", format!("condition #{idx}"), "Group Name", msg);
            f.rule_index = Some(idx);
            f.with_file("maps/m1/mission.json")
        };
        let base = vec![rule_warning(2, "group 'A' is empty"), Finding::new(Level::Error, "\"Spawn\"", "rule", "", "bad").with_file("maps/m1/mission.json")];
        let mut found = vec![rule_warning(5, "group 'A' is empty"), rule_warning(6, "group 'A' is empty"), rule_warning(7, "group 'B' is empty"), base[1].clone()];
        mark_inherited(&mut found, &base);
        let flags: Vec<bool> = found.iter().map(|f| f.inherited).collect();
        assert_eq!(flags, [true, false, false, false], "the shifted index still matches once; an error is never marked");
    }

    #[test]
    fn a_map_the_mod_leaves_as_the_base_has_it_is_not_checked_at_all() {
        let (base, mod_dir) = (base_with_a_map("same"), scratch("same-mod"));
        put(&mod_dir, "maps/m1/map.json", std::fs::read(base.join("maps/m1/map.json")).unwrap());
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        assert!(found.iter().all(|f| !f.file.starts_with("maps/")), "{:?}", lines(&found));
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_new_ship_must_state_what_the_loader_would_default_and_one_that_extends_or_changes_a_retail_ship_need_not() {
        let (base, mod_dir) = (scratch("newship"), scratch("newship-mod"));
        put_json(&base, "data/weapons/guns.json", json!({"Gun": gun()}));
        put_json(&base, "data/weapons/bullets.json", json!({"B": bullet()}));
        put(&base, "ships/readme.txt", "x");
        put_json(&base, "ships/Ship_Retail/ship.json", new_ship(json!({})));
        for id in ["Ship_Empty", "Ship_Extends", "Ship_Retail", "Ship_NoRace", "Ship_Full"] {
            put(&mod_dir, &format!("ships/{id}/model.glb"), small_model(false));
        }
        // the tester's file: a brand-new ship that says only race "", points and skirmish
        put_json(&mod_dir, "ships/Ship_Empty/ship.json", json!({"race": "", "points": 0, "skirmish": false}));
        put_json(&mod_dir, "ships/Ship_Extends/ship.json", json!({"extends": "Ship_Retail", "points": 100}));
        put_json(&mod_dir, "ships/Ship_Retail/ship.json", json!({"points": 7}));
        let mut no_race = new_ship(json!({}));
        no_race.as_object_mut().unwrap().remove("race");
        put_json(&mod_dir, "ships/Ship_NoRace/ship.json", no_race);
        put_json(&mod_dir, "ships/Ship_Full/ship.json", new_ship(json!({})));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        let mut empty: Vec<&str> = found.iter().filter(|f| f.file == "ships/Ship_Empty/ship.json" && f.level == Level::Error).map(|f| f.pointer.as_str()).collect();
        empty.sort();
        let mut want = vec!["/race", "/core_hp", "/physics/Mass", "/physics/MaxThrust", "/physics/MaxSpeed", "/physics/RotationalFriction", "/physics/MaxAngularAcceleration"];
        want.sort();
        assert_eq!(empty, want, "{all}");
        assert!(has(&found, Level::Error, "ships/Ship_Empty/ship.json", "race", "`race` is empty"), "{all}");
        assert!(has(&found, Level::Error, "ships/Ship_Empty/ship.json", "core_hp", "a new ship must state `core_hp`"), "{all}");
        assert!(has(&found, Level::Error, "ships/Ship_NoRace/ship.json", "race", "a new ship must state `race`"), "{all}");
        for ok in ["Ship_Extends", "Ship_Retail", "Ship_Full"] {
            assert!(!found.iter().any(|f| f.file == format!("ships/{ok}/ship.json") && f.level == Level::Error), "{ok}: {all}");
        }
        assert_eq!(crate::authoring::required_new("ships/X/ship.json"), crate::data::SHIP_REQUIRED_NEW);
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn ship_errors_show_while_the_weapon_tables_fail() {
        let (base, mod_dir) = (scratch("both"), scratch("both-mod"));
        put_json(&base, "data/weapons/guns.json", json!({"Gun": gun()}));
        put_json(&base, "data/weapons/bullets.json", json!({"B": bullet()}));
        put(&base, "ships/readme.txt", "x");
        put(&mod_dir, "ships/Ship_A/model.glb", small_model(false));
        put_json(&mod_dir, "ships/Ship_A/ship.json", new_ship(json!({"guns": {"Mount_1": {"gun": "Gun", "pos": [0, 0, 0], "rot": [0, 0, 0]}}})));
        put_json(&mod_dir, "data/weapons/bullets.json", json!({"B_New": {"lifetime": 1}}));
        let found = check_mod_with(&mod_dir, Some(&base), &[]);
        let all = lines(&found).join("\n");
        assert!(found.iter().any(|f| f.level == Level::Error && f.file == "data/weapons/bullets.json" && f.pointer == "/B_New/damage"), "{all}");
        assert!(has(&found, Level::Error, "ships/Ship_A/ship.json", "guns.Mount_1", "arc_deg"), "the ship's own error shows with the bullets, at the mount: {all}");
        assert!(!all.contains("unknown weapon"), "{all}");
        std::fs::remove_dir_all(base).unwrap();
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_damaged_variant_of_a_section_that_is_not_swappable_is_never_shown() {
        let mod_dir = scratch("swappable");
        // The model's `HullDamage_Two` stands in for a section of layer `Hull_Two`.
        let section = |swappable: bool| json!({"Two": {"layer": "Hull_Two", "material": "Wood", "hp": 1, "core_pct": 1, "vital_ship": true, "vital_speed": false, "vital_turn": false, "swappable": swappable}});
        put(&mod_dir, "ships/Ship_W/model.glb", small_model(true));
        put_json(&mod_dir, "ships/Ship_W/ship.json", json!({"sections": section(true)}));
        let warned = |found: &[Finding]| has(found, Level::Warning, "ships/Ship_W/model.glb", "HullDamage_Two", "no swappable section");
        assert!(!warned(&check_mod_with(&mod_dir, None, &[])), "a swappable section shows it");
        put_json(&mod_dir, "ships/Ship_W/ship.json", json!({"sections": section(false)}));
        let found = check_mod_with(&mod_dir, None, &[]);
        assert!(warned(&found), "{:?}", lines(&found));
        std::fs::remove_dir_all(mod_dir).unwrap();
    }

    #[test]
    fn a_folder_that_is_not_there_is_one_error() {
        let found = check_mod(Path::new("/nonexistent/procyon/mod"), None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].level, Level::Error);
    }

    #[test]
    fn the_retail_style_mods_of_the_project_have_no_errors_without_assets() {
        let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        for entry in std::fs::read_dir(&mods).unwrap().flatten().filter(|e| e.path().is_dir()) {
            let found = check_mod_with(&entry.path(), None, &[]);
            let errors: Vec<_> = lines(&found).into_iter().zip(&found).filter(|(_, f)| f.level == Level::Error).map(|(l, _)| l).collect();
            assert!(errors.is_empty(), "{}: {errors:#?}", entry.path().display());
        }
    }

    /// A mod that lists a dependency before the mod that requires it: every mod is still laid over all the mods it requires.
    #[test]
    fn required_mods_are_laid_in_dependency_order_whatever_order_they_are_listed_in() {
        let (a, b, mod_dir) = (scratch("req-a"), scratch("req-b"), scratch("req-mod"));
        put_json(&b, "ships/Ship_B/ship.json", json!({"core_hp": 10, "points": 5}));
        put_json(&a, "ships/Ship_A/ship.json", json!({"extends": "Ship_B", "points": 7}));
        put_json(&mod_dir, "mod.json", json!({"id": "m", "requires": ["B", "A"]}));
        put_json(&mod_dir, "ships/Ship_M/ship.json", json!({"extends": "Ship_A"}));
        let installed = [
            Installed { id: "A".into(), dir: a.clone(), requires: vec!["B".into()], ..Installed::default() },
            Installed { id: "B".into(), dir: b.clone(), ..Installed::default() },
        ];
        let found = check_mod_with(&mod_dir, None, &installed);
        assert!(!found.iter().any(|f| f.level == Level::Error || f.message.contains("extend a retail file")), "{:?}", lines(&found));
        for d in [a, b, mod_dir] {
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    /// `$remove` in a list an `extends` file merges by key is the overlay's, not an unknown key; anywhere else it is.
    #[test]
    fn remove_markers_of_keyed_lists_are_not_unknown_keys() {
        let mod_dir = scratch("remove-marker");
        put_json(&mod_dir, "maps/m/map.json", json!({"extends": "m", "objects": [{"id": 3, "$remove": true}]}));
        put_json(&mod_dir, "maps/n/map.json", json!({"objects": [{"id": 3, "$remove": true}]}));
        let found = check_mod_with(&mod_dir, None, &[]);
        let unknown = |file: &str| found.iter().any(|f| f.file == file && f.message.contains("unknown key '$remove'"));
        assert!(!unknown("maps/m/map.json"), "{:?}", lines(&found));
        assert!(unknown("maps/n/map.json"), "without extends nothing reads it: {:?}", lines(&found));
        std::fs::remove_dir_all(mod_dir).unwrap();
    }
}
