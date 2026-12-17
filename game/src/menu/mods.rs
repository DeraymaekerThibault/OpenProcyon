//! The Mods screen's model: the installed mod folders and which are on (`modding.rs` owns discovery and `mods.json`), plus the
//! table's sort, category filter and scroll. The asset overlay is built once at launch, so a change takes effect on the next start.
//! Also the HD skies bake (`SkyBake`), which the screen starts for players who have no Python: the skies are made from each
//! player's own copy, so they cannot ship and every player bakes them once. And whether each mod changes gameplay or only looks
//! (`ModKind`), found in the background when the screen first opens: what decides whether two machines may play a network match.
use bevy::prelude::*;
use std::path::Path;
use std::process::Child;
use std::sync::{Arc, Mutex, mpsc};

use crate::modding::Installed;
use crate::setup::ToolMsg;

/// The mod folder the sky baker writes (`MOD["id"]` in `tools/bake_sky.py`).
pub const HD_SKIES: &str = "hd-skies";
/// The bundled Remaster look (`mods/remaster`). The Graphics page lists it with every other mod that ships a render profile.
pub const REMASTER: &str = "remaster";
/// Mods whose panel offers the bake: the skies themselves, and the remaster look that is "best with HD skies".
const BAKE_FROM: [&str; 2] = [HD_SKIES, REMASTER];

/// Whether `dir` ships a render profile. The Graphics page lists every installed mod that does, plus Classic.
pub fn brings_profile(dir: &Path) -> bool {
    dir.join(crate::render::PROFILE).is_file()
}

/// The look that loads: the last enabled mod with a render profile. A later mod's `look.json` replaces an earlier one.
/// None is the classic look.
pub fn active_look(mods: &[Installed]) -> Option<&Installed> {
    mods.iter().rev().find(|m| m.enabled && brings_profile(&m.dir))
}

/// The graphics mod after the one that loads, in list order. None is Classic (nothing on, or the last mod was showing).
pub fn next_look(mods: &[Installed]) -> Option<&str> {
    let current = active_look(mods).map(|m| m.id.as_str());
    let mut ids = mods.iter().filter(|m| brings_profile(&m.dir)).map(|m| m.id.as_str());
    match current {
        None => ids.next(),
        Some(id) => ids.skip_while(|x| *x != id).nth(1),
    }
}

/// Classic (`id` none) or one graphics mod. Every other mod that brings a profile is switched off, so the list matches
/// the profile that loads. Mods without a profile are left as they are. Returns whether the list changed.
pub fn choose_look(mods: &mut [Installed], id: Option<&str>) -> bool {
    let mut changed = false;
    for m in mods.iter_mut() {
        if !brings_profile(&m.dir) {
            continue;
        }
        let on = id == Some(m.id.as_str());
        if m.enabled != on {
            m.enabled = on;
            changed = true;
        }
    }
    changed
}

/// Not retail: the HD skies bake, the importer's `--bake-skies` (`tools/bake_sky.py`) on the imported assets, written into the player's
/// mods folder. The new skies show from the next start, like any mod change.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum SkyBake {
    #[default]
    Idle,
    /// `step` of `total` pieces done (0 before the first), `percent` of the whole when the baker says.
    Running {
        step: u32,
        total: u32,
        percent: Option<u32>,
    },
    Done,
    /// Why it failed (or could not start).
    Failed(String),
}

/// The running bake's process and output. Dropping it (stopping the bake, quitting the game) stops the process.
#[derive(Resource, Default)]
pub struct BakeJob(Option<Job>);

struct Job {
    rx: Mutex<mpsc::Receiver<ToolMsg>>,
    child: Arc<Mutex<Child>>,
    /// The bake's standard input, held open: the baker (`--watch-stdin`) stops when it closes, with its workers. Killing the
    /// child alone is not enough: the release's one-file importer runs Python under a launcher that a kill leaves behind.
    _stdin: Option<std::process::ChildStdin>,
    /// The last line that was not progress: the reason when the bake fails.
    last: String,
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

/// Quitting stops the bake (its workers follow their parent, `stop_with_parent` in the baker).
pub fn stop_bake_on_exit(mut exit: MessageReader<AppExit>, mut job: ResMut<BakeJob>) {
    if exit.read().count() > 0 && job.0.is_some() {
        job.0 = None;
    }
}

/// Applies the running bake's output to the Mods screen (`ModList::bake`); on success the list is read again so the new
/// mod shows, and switched on.
pub fn poll_bake(mut job: ResMut<BakeJob>, mut mods: ResMut<ModList>) {
    let Some(running) = job.bypass_change_detection().0.as_mut() else { return };
    let msgs: Vec<ToolMsg> = running.rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    for msg in msgs {
        let finished = match msg {
            ToolMsg::Line(line) => {
                mods.bake_line(&line, &mut running.last);
                false
            }
            ToolMsg::Exit(Ok(())) => {
                let fresh = crate::modding::installed(crate::bundled_mods_dir().as_deref());
                mods.baked(fresh, crate::campaign::user_dir().as_deref());
                true
            }
            ToolMsg::Exit(Err(reason)) => {
                mods.bake = SkyBake::Failed(if running.last.is_empty() { reason } else { format!("{reason} {}", running.last) });
                true
            }
        };
        if finished {
            job.0 = None;
            return;
        }
    }
}

/// What switching a mod on does to the simulation: computed by laying it over the base import alone and comparing the simulation
/// data digest of a network match (`commands::net::digest::mod_changes`), never declared by the mod. Only a gameplay mod must be on
/// both machines of a match.
#[derive(Clone, Debug, PartialEq)]
pub enum ModKind {
    /// The items it changes (`ship <id>`, `gun <id>`, `map <id>`, a table's path).
    Gameplay(Vec<String>),
    Looks,
    /// It could not be checked: its data does not load on the base import alone (it may need another mod), or there is no import.
    Unknown(String),
}

/// The running gameplay check: one worker thread, asked for each mod folder once, answering `(mod folder, kind)` as each is done.
/// Started when the Mods screen first opens; a folder that shows up later (the HD skies a bake made) is asked then.
#[derive(Resource, Default)]
pub struct KindCheck {
    rx: Option<Mutex<mpsc::Receiver<(std::path::PathBuf, ModKind)>>>,
    ask: Option<mpsc::Sender<std::path::PathBuf>>,
    /// The folders asked so far.
    asked: std::collections::HashSet<std::path::PathBuf>,
}

/// Asks the gameplay check about every installed mod not asked yet, starting its thread the first time. Runs while the Mods screen
/// shows. PROVISIONAL: about a second a mod (a partial overlay and the ship data read again); results arrive one by one and are not
/// kept between runs.
pub fn start_kind_check(mods: Res<ModList>, mut check: ResMut<KindCheck>) {
    let new: Vec<std::path::PathBuf> = mods.mods.iter().map(|m| m.dir.clone()).filter(|d| !check.asked.contains(d)).collect();
    if new.is_empty() {
        return;
    }
    if check.ask.is_none() {
        let (ask, asked) = mpsc::channel::<std::path::PathBuf>();
        let (tx, rx) = mpsc::channel();
        check.rx = Some(Mutex::new(rx));
        check.ask = Some(ask);
        let base = crate::base_assets();
        // Ends when `KindCheck` (the asking side) is dropped.
        std::thread::spawn(move || {
            use crate::commands::net::digest;
            let base_digests = crate::data::Library::read(&base).map(|lib| digest::all_digests(&base, &lib));
            // A folder of its own: two checks of one process (tests) must not overlay into the same one.
            static WORKERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = WORKERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let scratch = std::env::temp_dir().join(format!("openprocyon-mod-check-{}-{n}", std::process::id()));
            for dir in asked {
                let kind = match &base_digests {
                    Err(e) => ModKind::Unknown(format!("the base import does not load: {e}")),
                    Ok(b) => match digest::mod_changes(&base, b, &dir, &scratch) {
                        Ok(items) if items.is_empty() => ModKind::Looks,
                        Ok(items) => ModKind::Gameplay(items),
                        Err(e) => ModKind::Unknown(e),
                    },
                };
                let name = dir.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                match &kind {
                    ModKind::Gameplay(items) => info!(
                        "mods: {name} changes gameplay: {}{}",
                        items.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
                        if items.len() > 5 { format!(" and {} more", items.len() - 5) } else { String::new() }
                    ),
                    ModKind::Looks => info!("mods: {name} changes only looks"),
                    ModKind::Unknown(why) => info!("mods: {name} could not be checked: {why}"),
                }
                if tx.send((dir, kind)).is_err() {
                    return;
                }
            }
        });
    }
    for dir in new {
        if check.ask.as_ref().is_some_and(|a| a.send(dir.clone()).is_ok()) {
            check.asked.insert(dir);
        }
    }
}

/// Reads the replaced files of the mods not read yet (`ModList::scan_files`) while the Mods screen shows: only then are conflicts
/// drawn, so a launch does not walk every mod folder.
pub fn scan_mod_files(mut mods: ResMut<ModList>) {
    if mods.mods.iter().any(|m| !mods.files.contains_key(&m.dir)) {
        mods.scan_files();
    }
}

/// Applies the gameplay check's results to the Mods screen (`ModList::kinds`).
pub fn poll_kind_check(check: Res<KindCheck>, mut mods: ResMut<ModList>) {
    let Some(rx) = &check.rx else { return };
    let done: Vec<_> = rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default();
    if !done.is_empty() {
        mods.kinds.extend(done);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModCol {
    Enabled,
    Name,
    /// Not retail: the gameplay check's verdict (`ModKind`).
    Effect,
    Version,
}

/// Not retail: a row of the Mods list: a category's heading (how many of its mods are on, whether its mods show) or a mod (an index
/// into `ModList::mods`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModRow<'a> {
    Category { name: &'a str, on: usize, total: usize, open: bool },
    Mod(usize),
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct ModList {
    pub mods: Vec<crate::modding::Installed>,
    pub sort: (ModCol, bool),
    /// First shown row of [`ModList::rows`].
    pub scroll: usize,
    /// The row picked for the right-hand panel (an index into `mods`, so sorting and filtering keep it).
    pub picked: Option<usize>,
    /// Not retail: only mods whose name or id holds this text show (typed on the page, case ignored).
    pub search: String,
    /// Not retail: categories whose mods are folded away under their heading (a search shows its matches all the same).
    pub collapsed: std::collections::BTreeSet<String>,
    pub bake: SkyBake,
    /// Each mod's gameplay check result, by its folder (`start_kind_check`); a mod not here is still being checked.
    pub kinds: std::collections::HashMap<std::path::PathBuf, ModKind>,
    /// Not retail: what each mod replaces whole (`modding::replaced_files`), by its folder: what two switched-on mods conflict on.
    /// Read while the Mods screen shows (`scan_mod_files`), not at launch; a mod not read yet shows no conflict.
    pub files: std::collections::HashMap<std::path::PathBuf, std::collections::BTreeSet<String>>,
}

/// Rows of the list the view draws; the view, the wheel and the scrollbar drag share it.
pub const MOD_ROWS: usize = 16;

impl ModList {
    pub fn load() -> Self {
        Self::from(crate::modding::installed(crate::bundled_mods_dir().as_deref()))
    }
    pub fn from(mods: Vec<crate::modding::Installed>) -> Self {
        ModList {
            mods,
            sort: (ModCol::Name, true),
            scroll: 0,
            picked: None,
            search: String::new(),
            collapsed: Default::default(),
            bake: SkyBake::Idle,
            kinds: Default::default(),
            files: Default::default(),
        }
    }
    /// Reads the replaced files of every mod not read yet (`files`).
    pub fn scan_files(&mut self) {
        for m in &self.mods {
            if !self.files.contains_key(&m.dir) {
                self.files.insert(m.dir.clone(), crate::modding::replaced_files(&m.dir));
            }
        }
    }
    /// What is wrong with mod `i` against this engine and the other installed mods (`Installed::warnings`), then its conflicts
    /// (`conflicts`): empty when nothing.
    pub fn warnings(&self, i: usize) -> Vec<String> {
        let mut out = self.mods.get(i).map(|m| m.warnings(&self.mods, crate::authoring::ENGINE_VERSION)).unwrap_or_default();
        out.extend(self.conflicts(i));
        out
    }
    /// Not retail: when mod `i` is on, one line per other switched-on mod that replaces some of the same files, saying which of the
    /// two loads later and so has its copies used. Mods load in the order of `mods` (the `mods.json` order).
    pub fn conflicts(&self, i: usize) -> Vec<String> {
        let Some(me) = self.mods.get(i).filter(|m| m.enabled) else { return vec![] };
        let Some(mine) = self.files.get(&me.dir).filter(|f| !f.is_empty()) else { return vec![] };
        let mut out = vec![];
        for (j, other) in self.mods.iter().enumerate().filter(|(j, m)| *j != i && m.enabled) {
            let shared = self.files.get(&other.dir).map_or(0, |f| f.intersection(mine).count());
            if shared == 0 {
                continue;
            }
            let files = if shared == 1 { "1 file".to_string() } else { format!("{shared} files") };
            out.push(if j > i {
                format!("\"{}\" loads later and replaces {files} of this mod", other.name)
            } else {
                format!("Replaces {files} of \"{}\", which loads earlier", other.name)
            });
        }
        out
    }
    /// Not retail: mod `i`'s place in the load order, `(n, of)` counted from 1 among the switched-on mods; `None` when it is off.
    pub fn load_order(&self, i: usize) -> Option<(usize, usize)> {
        let on: Vec<usize> = (0..self.mods.len()).filter(|&k| self.mods[k].enabled).collect();
        on.iter().position(|&k| k == i).map(|n| (n + 1, on.len()))
    }
    /// Not retail: moves switched-on mod `i` one place earlier or `later` in the load order (past the next switched-on mod; a later
    /// mod's files win) and saves `mods.json`. The pick follows the mod.
    pub fn move_mod(&mut self, i: usize, later: bool) {
        if self.reorder(i, later)
            && let Some(dir) = crate::campaign::user_dir()
        {
            crate::modding::save_enabled_in(&dir, &self.mods);
        }
    }
    /// [`ModList::move_mod`] without the save: whether anything moved.
    fn reorder(&mut self, i: usize, later: bool) -> bool {
        if !self.mods.get(i).is_some_and(|m| m.enabled) {
            return false;
        }
        let next = if later { (i + 1..self.mods.len()).find(|&k| self.mods[k].enabled) } else { (0..i).rev().find(|&k| self.mods[k].enabled) };
        let Some(j) = next else { return false };
        self.mods.swap(i, j);
        if self.picked == Some(i) {
            self.picked = Some(j);
        } else if self.picked == Some(j) {
            self.picked = Some(i);
        }
        true
    }
    /// Mod `i`'s gameplay badge for its panel (the Effect line; a mod's own `category` may say Gameplay for a camera mod, this is computed): `looks only`, `changes gameplay (N items)`, `checking...` or `not checked`.
    pub fn kind_label(&self, i: usize) -> String {
        match self.mods.get(i).and_then(|m| self.kinds.get(&m.dir)) {
            None => "checking...".into(),
            Some(ModKind::Looks) => "looks only".into(),
            Some(ModKind::Gameplay(items)) if items.len() == 1 => "changes gameplay (1 item)".into(),
            Some(ModKind::Gameplay(items)) => format!("changes gameplay ({} items)", items.len()),
            Some(ModKind::Unknown(_)) => "not checked".into(),
        }
    }
    /// Mod `i`'s gameplay check result; `None` while it is being checked.
    pub fn kind(&self, i: usize) -> Option<&ModKind> {
        self.mods.get(i).and_then(|m| self.kinds.get(&m.dir))
    }
    /// Whether mod `i`'s panel offers to bake the HD skies.
    pub fn offers_bake(&self, i: usize) -> bool {
        self.mods.get(i).is_some_and(|m| BAKE_FROM.contains(&m.id.as_str()))
    }
    /// Whether the bake writes the stars as their own cube: for the remaster look's `sky` block, which twinkles them, when it is
    /// on. Without the block a separate stars cube is not drawn, so the stars stay in the sky picture.
    /// PROVISIONAL: switching the remaster look on or off after baking needs a new bake for the stars to match.
    fn split_stars(&self) -> bool {
        self.mods.iter().any(|m| m.id == "remaster" && m.enabled)
    }
    /// Starts the bake, or stops the one running.
    pub fn bake_or_stop(&mut self, job: &mut BakeJob) {
        if job.0.take().is_some() {
            self.bake = SkyBake::Idle;
            return;
        }
        let Some(out) = crate::modding::mods_dir().map(|d| d.join(HD_SKIES)) else {
            self.bake = SkyBake::Failed("There is no user folder to put the skies in.".into());
            return;
        };
        let assets = crate::base_assets();
        let assets = std::path::absolute(&assets).unwrap_or(assets);
        let mut args = vec!["--bake-skies".into(), "--watch-stdin".into(), "--assets".into(), assets.into_os_string(), "--out".into(), out.into_os_string()];
        if self.split_stars() {
            args.push("--split-stars".into());
        }
        let (tx, rx) = mpsc::channel();
        self.bake = match crate::setup::spawn_tool(&args, true, tx) {
            Ok((_, child)) => {
                let stdin = child.lock().ok().and_then(|mut c| c.stdin.take());
                job.0 = Some(Job { rx: Mutex::new(rx), child, _stdin: stdin, last: String::new() });
                SkyBake::Running { step: 0, total: 0, percent: None }
            }
            Err(reason) => SkyBake::Failed(reason),
        };
    }
    /// One output line of the bake: `[n/total] what (p%)` moves the progress on, anything else is kept in `last`.
    fn bake_line(&mut self, line: &str, last: &mut String) {
        match crate::setup::parse_progress(line) {
            Some((step, total, _, percent)) => {
                let next = SkyBake::Running { step, total, percent };
                if self.bake != next {
                    self.bake = next;
                }
            }
            None if !line.trim().is_empty() => *last = line.trim().to_owned(),
            None => {}
        }
    }
    /// The bake finished: `fresh` is the mod list read again; the skies are switched on (saved in `user`'s `mods.json`) and the
    /// picked row stays on the same mod.
    fn baked(&mut self, fresh: Vec<Installed>, user: Option<&Path>) {
        let picked = self.picked.and_then(|i| self.mods.get(i)).map(|m| m.id.clone());
        self.mods = fresh;
        self.files.clear(); // read again while the screen shows (a new bake may change the skies' files)
        self.picked = picked.and_then(|id| self.mods.iter().position(|m| m.id == id));
        match self.mods.iter_mut().find(|m| m.id == HD_SKIES) {
            Some(skies) => {
                if !skies.enabled {
                    skies.enabled = true;
                    if let Some(dir) = user {
                        crate::modding::save_enabled_in(dir, &self.mods);
                    }
                }
                self.bake = SkyBake::Done;
            }
            None => self.bake = SkyBake::Failed("The baker finished but no HD skies mod is installed.".into()),
        }
    }
    /// Whether the mod `id` is installed and switched on.
    pub fn enabled(&self, id: &str) -> bool {
        self.mods.iter().any(|m| m.id == id && m.enabled)
    }
    /// Sets mod `id` and saves `mods.json` when that changes it. A mod that is not installed is left for the next launch.
    pub fn set_enabled(&mut self, id: &str, on: bool) {
        let Some(m) = self.mods.iter_mut().find(|m| m.id == id) else { return };
        if m.enabled == on {
            return;
        }
        m.enabled = on;
        if let Some(dir) = crate::campaign::user_dir() {
            crate::modding::save_enabled_in(&dir, &self.mods);
        }
    }
    /// The name the Graphics page shows for the look that loads: Classic, or the last enabled mod that ships a render profile.
    pub fn look_name(&self) -> String {
        active_look(&self.mods).map(|m| m.name.clone()).unwrap_or_else(|| "Classic".into())
    }
    /// No graphics mod is on, so the quality groups have nothing to turn down.
    pub fn classic_look(&self) -> bool {
        active_look(&self.mods).is_none()
    }
    /// The next click on the Look row: Classic, then each graphics mod in list order, then Classic again.
    pub fn cycle_look(&mut self) {
        let next = next_look(&self.mods).map(str::to_string);
        self.set_look(next.as_deref());
    }
    /// Writes the Look row into the mod list. `None` is Classic. Saves `mods.json` when the list changes.
    pub fn set_look(&mut self, id: Option<&str>) {
        if choose_look(&mut self.mods, id)
            && let Some(dir) = crate::campaign::user_dir()
        {
            crate::modding::save_enabled_in(&dir, &self.mods);
        }
    }
    /// Flips mod `i` (an index into `mods`) and saves `mods.json`.
    pub fn toggle(&mut self, i: usize) {
        let Some(m) = self.mods.get_mut(i) else { return };
        m.enabled = !m.enabled;
        if let Some(dir) = crate::campaign::user_dir() {
            crate::modding::save_enabled_in(&dir, &self.mods);
        }
    }
    /// Sorting by the same column again reverses it.
    pub fn sort_by(&mut self, col: ModCol) {
        self.sort = (col, if self.sort.0 == col { !self.sort.1 } else { true });
        self.scroll = 0;
    }
    /// Indices into `mods` of the mods the search lets through, sorted by the picked column.
    pub fn shown(&self) -> Vec<usize> {
        let needle = self.search.trim().to_lowercase();
        let mut rows: Vec<usize> =
            (0..self.mods.len()).filter(|&i| needle.is_empty() || [&self.mods[i].name, &self.mods[i].id].iter().any(|t| t.to_lowercase().contains(&needle))).collect();
        let key = |i: usize| {
            let m = &self.mods[i];
            match self.sort.0 {
                ModCol::Enabled => (!m.enabled).to_string(),
                ModCol::Name => m.name.to_lowercase(),
                ModCol::Effect => match self.kind(i) {
                    Some(ModKind::Gameplay(_)) => "0",
                    Some(ModKind::Looks) => "1",
                    Some(ModKind::Unknown(_)) => "2",
                    None => "3",
                }
                .into(),
                ModCol::Version => m.version.clone(),
            }
        };
        rows.sort_by_key(|&i| (key(i), self.mods[i].name.to_lowercase()));
        if !self.sort.1 {
            rows.reverse();
        }
        rows
    }
    /// Not retail: the list as shown: each category with a mod the search lets through gets a heading (with how many of all its
    /// mods are on), then its shown mods unless it is folded away.
    pub fn rows(&self) -> Vec<ModRow<'_>> {
        let shown = self.shown();
        let mut rows = vec![];
        for name in self.mods.iter().map(|m| m.category.as_str()).collect::<std::collections::BTreeSet<_>>() {
            let mine: Vec<usize> = shown.iter().copied().filter(|&i| self.mods[i].category == name).collect();
            if mine.is_empty() {
                continue;
            }
            let all = self.mods.iter().filter(|m| m.category == name);
            let (on, total) = all.fold((0, 0), |(on, total), m| (on + m.enabled as usize, total + 1));
            let open = !self.collapsed.contains(name) || !self.search.trim().is_empty();
            rows.push(ModRow::Category { name, on, total, open });
            if open {
                rows.extend(mine.into_iter().map(ModRow::Mod));
            }
        }
        rows
    }
    /// Fold a category's mods away, or show them again.
    /// While a search shows every group open, a heading does nothing (the fold would only show once the search is cleared).
    pub fn toggle_group(&mut self, category: &str) {
        if !self.search.trim().is_empty() {
            return;
        }
        if !self.collapsed.remove(category) {
            self.collapsed.insert(category.to_owned());
        }
        self.clamp_scroll();
    }
    /// A key typed on the page edits the search: characters add, Backspace removes the last one.
    pub fn type_search(&mut self, key: &bevy::input::keyboard::Key) {
        use bevy::input::keyboard::Key;
        match key {
            Key::Character(c) if self.search.chars().count() < 24 => self.search.extend(c.chars().filter(|c| !c.is_control())),
            Key::Space if !self.search.is_empty() && self.search.chars().count() < 24 => self.search.push(' '),
            Key::Backspace => {
                self.search.pop();
            }
            _ => return,
        }
        self.clamp_scroll();
    }
    fn clamp_scroll(&mut self) {
        self.scroll = self.scroll.min(self.rows().len().saturating_sub(MOD_ROWS));
    }
}

/// Not retail: typing on the Mods page filters the list by name (`ModList::search`); keys held with Ctrl, Alt or Super are shortcuts,
/// not text. (The developer console only opens in a battle, so it never types here.)
pub(super) fn search_text(
    mut keys: MessageReader<bevy::input::keyboard::KeyboardInput>,
    held: Res<ButtonInput<KeyCode>>,
    state: Res<State<super::Screen>>,
    mut mods: ResMut<ModList>,
) {
    let modifier = held.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::AltLeft, KeyCode::AltRight, KeyCode::SuperLeft, KeyCode::SuperRight]);
    for k in keys.read().filter(|k| k.state.is_pressed()) {
        if *state.get() == super::Screen::Mods && !modifier {
            mods.type_search(&k.logical_key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(name: &str, category: &str, enabled: bool) -> crate::modding::Installed {
        crate::modding::Installed {
            id: name.into(),
            name: name.into(),
            version: "1".into(),
            description: String::new(),
            category: category.into(),
            dir: Default::default(),
            enabled,
            default: false,
            format: 1,
            game_version: String::new(),
            requires: vec![],
        }
    }
    /// Not retail: the load order is the switched-on mods in list order; a move skips switched-off mods and the pick follows.
    #[test]
    fn a_switched_on_mod_moves_earlier_or_later_past_the_next_switched_on_mod() {
        let mut l = ModList::from(vec![m("a", "Ships", true), m("b", "Ships", true), m("off", "Ships", false), m("c", "Ships", true)]);
        l.picked = Some(1);
        assert_eq!((l.load_order(1), l.load_order(2)), (Some((2, 3)), None));
        assert!(l.reorder(1, true), "b goes after c, past the switched-off mod");
        let ids: Vec<&str> = l.mods.iter().map(|m| m.id.as_str()).collect();
        assert_eq!((ids, l.picked, l.load_order(3)), (vec!["a", "c", "off", "b"], Some(3), Some((3, 3))));
        assert!(!l.reorder(3, true), "already last");
        assert!(!l.reorder(2, false), "a switched-off mod has no place in the order");
        assert!(l.reorder(1, false));
        assert_eq!(l.mods[0].id, "c");
    }
    /// Not retail: two switched-on mods that replace the same file are flagged on both, naming the one whose copy is used.
    #[test]
    fn mods_that_replace_the_same_files_are_flagged_with_the_winner() {
        let root = std::env::temp_dir().join(format!("procyon-mod-conflicts-{}", std::process::id()));
        let put = |m: &str, rel: &str, text: &str| {
            let p = root.join(m).join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        for d in ["a", "b", "c"] {
            put(d, "mod.json", "{}");
            put(d, "data/boarding.json", "{}"); // merged by key: never a conflict
        }
        put("a", "ships/S/ship.json", r#"{"speed": 1}"#);
        put("a", "maps/m/map.json", "{}");
        put("b", "ships/S/ship.json", r#"{"speed": 2}"#);
        put("b", "maps/m/map.json", "{}");
        put("c", "ships/S/ship.json", r#"{"extends": "S"}"#); // combines with the layer below: not a conflict
        let mods: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|d| {
                let mut x = m(d, "Ships", true);
                x.dir = root.join(d);
                x
            })
            .collect();
        put("a", "LICENSE", "mine"); // the top of the folder is no asset: never a conflict
        put("b", "LICENSE", "theirs");
        put("a", "textures/Hull_Wood.png", "a");
        put("b", "textures/hull_wood.PNG", "b"); // the same texture, whatever the case
        let mut l = ModList::from(mods);
        assert!(l.conflicts(0).is_empty(), "not read until the Mods screen shows");
        l.scan_files();
        let key = format!("texture {}", crate::retail_tex::key("Hull_Wood"));
        assert_eq!(l.files[&root.join("a")].iter().cloned().collect::<Vec<_>>(), ["maps/m/map.json".to_string(), "ships/s/ship.json".into(), key]);
        let flag = r#""b" loads later and replaces 3 files of this mod"#;
        assert_eq!(l.conflicts(0), [flag]);
        assert_eq!(l.conflicts(1), [r#"Replaces 3 files of "a", which loads earlier"#]);
        assert!(l.conflicts(2).is_empty() && l.warnings(0).contains(&flag.to_string()));
        l.mods[1].enabled = false;
        assert!(l.conflicts(0).is_empty() && l.conflicts(1).is_empty(), "only switched-on mods conflict");
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn mods_sort_and_reverse() {
        let mut l = ModList::from(vec![m("b", "Ships", false), m("A", "Visuals", true), m("c", "Ships", true)]);
        assert_eq!(l.shown(), [1, 0, 2], "by name, case-insensitive");
        l.sort_by(ModCol::Name);
        assert_eq!(l.shown(), [2, 0, 1], "same column again reverses");
        l.sort_by(ModCol::Enabled);
        assert_eq!(l.shown()[2], 0, "enabled first, the disabled mod last");
    }
    #[test]
    fn mods_group_by_category_fold_away_and_a_search_finds_them() {
        let mut l = ModList::from(vec![m("b", "Ships", false), m("A", "Visuals", true), m("c", "Ships", true)]);
        assert_eq!(
            l.rows(),
            [
                ModRow::Category { name: "Ships", on: 1, total: 2, open: true },
                ModRow::Mod(0),
                ModRow::Mod(2),
                ModRow::Category { name: "Visuals", on: 1, total: 1, open: true },
                ModRow::Mod(1)
            ]
        );
        l.toggle_group("Ships");
        assert_eq!(l.rows().len(), 3);
        l.type_search(&bevy::input::keyboard::Key::Character("C".into()));
        assert_eq!(l.rows(), [ModRow::Category { name: "Ships", on: 1, total: 2, open: true }, ModRow::Mod(2)], "a search opens the folded group");
        l.toggle_group("Ships");
        assert!(l.collapsed.contains("Ships"), "a heading does nothing while searching");
        l.type_search(&bevy::input::keyboard::Key::Backspace);
        assert_eq!(l.search, "");
        assert_eq!(l.rows().len(), 3, "folded again once the search is gone");
    }
    #[test]
    fn pick_survives_sort_and_search() {
        let mut l = ModList::from(vec![m("b", "Ships", false), m("A", "Visuals", true)]);
        l.picked = Some(0);
        l.sort_by(ModCol::Name);
        l.search = "a".into();
        assert_eq!(l.picked, Some(0));
        assert_eq!(l.shown(), [1]);
    }
    #[test]
    fn bake_progress_and_the_reason_it_failed() {
        let mut l = ModList::from(vec![]);
        let mut last = String::new();
        l.bake_line("[3/30] face 2 band 0: 19 skies shaded (10%)", &mut last);
        assert_eq!(l.bake, SkyBake::Running { step: 3, total: 30, percent: Some(10) });
        l.bake_line("no sky models in C:/x/models/sky: import the game first", &mut last);
        l.bake_line("", &mut last);
        assert_eq!(l.bake, SkyBake::Running { step: 3, total: 30, percent: Some(10) }, "other lines leave the progress");
        assert_eq!(last, "no sky models in C:/x/models/sky: import the game first");
    }
    #[test]
    fn a_finished_bake_switches_the_skies_on_and_keeps_the_pick() {
        let mut l = ModList::from(vec![m("remaster", "Visuals", true)]);
        l.picked = Some(0);
        assert!(l.offers_bake(0));
        l.baked(vec![m(HD_SKIES, "Visuals", false), m("remaster", "Visuals", true)], None);
        assert_eq!(l.bake, SkyBake::Done);
        assert!(l.mods[0].enabled, "the new skies are on");
        assert_eq!(l.picked, Some(1), "still the remaster row");
        l.baked(vec![m("remaster", "Visuals", true)], None);
        assert!(matches!(l.bake, SkyBake::Failed(_)), "no skies mod after the bake");
        assert!(!ModList::from(vec![m("game-speed", "Rules", false)]).offers_bake(0));
        assert!(l.split_stars(), "the remaster look is on: its sky block twinkles a separate stars cube");
        l.mods[0].enabled = false;
        assert!(!l.split_stars());
    }

    #[test]
    fn the_look_row_is_classic_or_one_graphics_mod() {
        let profile = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../mods/remaster");
        let plain = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert!(brings_profile(&profile) && !brings_profile(&plain));
        let mut mods = vec![
            Installed { id: "speed".into(), name: "Speed".into(), dir: plain, enabled: true, ..Installed::default() },
            Installed { id: "remaster".into(), name: "Remaster look".into(), dir: profile.clone(), enabled: false, ..Installed::default() },
            Installed { id: "other".into(), name: "Other look".into(), dir: profile, enabled: true, ..Installed::default() },
        ];
        assert_eq!(active_look(&mods).map(|m| m.id.as_str()), Some("other"), "the later graphics mod is the one that loads");
        assert_eq!(next_look(&mods), None, "the last graphics mod's next click is Classic");
        assert!(choose_look(&mut mods, Some("remaster")));
        assert!(mods[0].enabled && mods[1].enabled && !mods[2].enabled, "one graphics mod; a rules mod stays on");
        assert!(!choose_look(&mut mods, Some("remaster")), "already that look");
        assert_eq!(next_look(&mods), Some("other"));
        assert!(choose_look(&mut mods, None));
        assert!(mods[0].enabled && !mods[1].enabled && !mods[2].enabled);
        assert_eq!(next_look(&mods), Some("remaster"));
        let list = ModList::from(mods);
        assert!(list.classic_look());
        assert_eq!(list.look_name(), "Classic");
    }

    #[test]
    fn the_gameplay_badge_reads_the_check_and_says_checking_until_it_is_done() {
        let mut l = ModList::from(vec![m("a", "Ships", true), m("b", "Visuals", true), m("c", "Ships", false), m("d", "Other", false)]);
        for (k, n) in ["a", "b", "c", "d"].iter().enumerate() {
            l.mods[k].dir = n.into();
        }
        l.kinds.insert("a".into(), ModKind::Gameplay(vec!["ship Ship_A".into(), "gun G".into()]));
        l.kinds.insert("b".into(), ModKind::Looks);
        l.kinds.insert("c".into(), ModKind::Unknown("needs another mod".into()));
        let labels: Vec<String> = (0..5).map(|i| l.kind_label(i)).collect();
        assert_eq!(labels, ["changes gameplay (2 items)", "looks only", "not checked", "checking...", "checking..."]);
        l.kinds.insert("a".into(), ModKind::Gameplay(vec!["ship Ship_A".into()]));
        assert_eq!(l.kind_label(0), "changes gameplay (1 item)");
    }

    /// The check as the Mods screen runs it, on the bundled mods: each asked once, results arrive in the background.
    /// A mod that shows up after the check started (the HD skies a bake made) is asked too, and only once.
    #[test]
    fn a_mod_added_later_is_checked_too() {
        let mut app = App::new();
        let mut first = m("a", "Ships", true);
        first.dir = "a".into();
        app.insert_resource(ModList::from(vec![first])).init_resource::<KindCheck>();
        app.add_systems(Update, start_kind_check);
        app.update();
        let mut skies = m(HD_SKIES, "Visuals", true);
        skies.dir = HD_SKIES.into();
        app.world_mut().resource_mut::<ModList>().mods.push(skies);
        app.update();
        app.update();
        let asked = &app.world().resource::<KindCheck>().asked;
        assert_eq!((asked.len(), asked.contains(std::path::Path::new(HD_SKIES))), (2, true));
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn the_check_finds_the_bundled_mods_looks_only_except_the_ship_mod() {
        if crate::data::ship_ids(crate::assets_dir()).is_empty() {
            eprintln!("skipped: no imported ships");
            return;
        }
        let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let user = std::env::temp_dir().join(format!("procyon-mod-check-user-{}", std::process::id()));
        let mut app = App::new();
        app.insert_resource(ModList::from(crate::modding::installed_in(&user, Some(&bundled)))).init_resource::<KindCheck>();
        app.add_systems(Update, (start_kind_check, poll_kind_check).chain());
        let start = std::time::Instant::now();
        loop {
            app.update();
            let l = app.world().resource::<ModList>();
            if l.kinds.len() == l.mods.len() {
                break;
            }
            assert!(start.elapsed().as_secs() < 120, "checked {} of {}", l.kinds.len(), l.mods.len());
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let l = app.world().resource::<ModList>();
        let kind = |id: &str| l.kinds[&l.mods.iter().find(|m| m.id == id).unwrap().dir].clone();
        for id in ["remaster", "faction-colors", "free-camera", "game-speed"] {
            assert_eq!(kind(id), ModKind::Looks, "{id}");
        }
        assert_eq!(kind("silver-skirmish"), ModKind::Gameplay(vec!["ship Ship_Pirate_Silver".into()]));
        assert_eq!(app.world().resource::<KindCheck>().asked.len(), l.mods.len(), "each mod asked once");
    }
}
