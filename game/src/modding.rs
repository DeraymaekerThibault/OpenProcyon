//! Mods: `--mod <dir>` (repeatable) overlays a folder onto the base assets. The merged tree is built once per launch under
//! `<assets>/../local/overlay` as symlinks (hard links, or copies, off Unix) so every loader, Bevy's included, sees a single root;
//! the base links of the previous build are reused while the base is unchanged (`build_overlay`).
//! Rules: a mod file replaces the base file of the same path (a new `ships/<id>/` or `maps/<id>/` folder is new content);
//! a JSON with `"extends": "Ship_Navy_Cutter"` is deep-merged over the same file of that base ship/map, so a new ship is a few lines.
//! Not retail: a mod's `textures/<retail texture name>.png` swaps that texture in every model of the overlay that uses it; only those
//! models are rewritten (`retexture_models`), the rest stay links.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

/// Every file under `dir`, as paths starting with `rel`. Links are followed (the imported assets and a built overlay are trees of
/// links); a mod folder is listed with [`walk_mod`] instead.
pub fn walk(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let r = rel.join(e.file_name());
        if e.file_type().is_ok_and(|t| t.is_dir()) { walk(&e.path(), &r, out) } else { out.push(r) }
    }
}

/// The files of a mod folder, like [`walk`], except that an entry that is a link (a symlink, or a junction on Windows) is neither
/// followed nor listed as a file: it goes to `links`. Mod files must be plain files.
pub fn walk_mod(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>, links: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let r = rel.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_symlink() => links.push(r),
            Ok(t) if t.is_dir() => walk_mod(&e.path(), &r, out, links),
            _ => out.push(r),
        }
    }
}

/// True when `name` is one file or folder name, which is what `extends` and a ship's `icon` hold: they become part of a path in the
/// overlay, so a separator, `..` or a drive is refused. Spaces are fine (retail effect names have them).
pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name != "." && name != ".." && !name.chars().any(|c| matches!(c, '/' | '\\' | ':') || c.is_control())
}

/// Puts files into an overlay. Each file is made under a name of its own and renamed over its place, so whatever was there (a link
/// to a base file, or one another game instance building the same `local/overlay` just made, #136) is replaced, never written
/// through. The folder a file goes in must be inside the overlay (checked once per folder, before anything is created there).
pub(crate) struct Writer {
    root: PathBuf,
    checked: HashSet<PathBuf>,
    /// Every file placed, in order: a reused overlay undoes what the mods placed (`build_overlay`).
    placed: Vec<PathBuf>,
    /// A file was copied, not linked: it does not follow the file it came from.
    copied: bool,
}

impl Writer {
    pub(crate) fn new(root: &Path) -> io::Result<Self> {
        Ok(Self { root: std::fs::canonicalize(root)?, checked: HashSet::new(), placed: vec![], copied: false })
    }

    /// Whether `dir` is inside the overlay: its nearest folder that exists, resolved, followed by the plain names still to be made.
    /// (The overlay itself may be missing for a moment: another instance building the same one deletes it, #136.)
    fn inside(&self, dir: &Path) -> io::Result<()> {
        let outside = || io::Error::other("the folder is outside the overlay");
        let (real, rest) = dir.ancestors().find_map(|d| Some((std::fs::canonicalize(d).ok()?, dir.strip_prefix(d).ok()?))).ok_or_else(outside)?;
        let plain = rest.components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if plain && real.join(rest).starts_with(&self.root) { Ok(()) } else { Err(outside()) }
    }

    /// Makes the folder of `to`, refusing one outside the overlay.
    fn folder(&mut self, to: &Path) -> io::Result<()> {
        let dir = to.parent().ok_or_else(|| io::Error::other("no folder"))?;
        if self.checked.contains(dir) {
            return Ok(());
        }
        self.inside(dir)?;
        std::fs::create_dir_all(dir)?;
        self.inside(dir)?;
        self.checked.insert(dir.to_path_buf());
        Ok(())
    }

    /// `make` writes the file at the path it is given; that file then takes the place of `to`. A folder another instance deleted
    /// in between is made again.
    fn place(&mut self, to: &Path, make: &dyn Fn(&Path) -> io::Result<()>) -> io::Result<()> {
        let name = to.file_name().ok_or_else(|| io::Error::other("no file name"))?.to_string_lossy();
        let tmp = to.with_file_name(format!(".{name}.{}.{:?}", std::process::id(), std::thread::current().id()));
        let mut attempt = 0;
        loop {
            self.folder(to)?;
            let _ = std::fs::remove_file(&tmp);
            match make(&tmp).and_then(|()| std::fs::rename(&tmp, to)) {
                Ok(()) => {
                    self.placed.push(to.to_path_buf());
                    return Ok(());
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    if attempt >= 16 || e.kind() != io::ErrorKind::NotFound {
                        return Err(e);
                    }
                    attempt += 1;
                    if let Some(dir) = to.parent() {
                        self.checked.remove(dir);
                    }
                }
            }
        }
    }

    /// Writes `bytes` as the file `to`.
    pub(crate) fn write(&mut self, to: &Path, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        self.place(to, &|tmp| std::fs::OpenOptions::new().write(true).create_new(true).open(tmp)?.write_all(bytes))
    }

    /// Puts `from` at `to`: a symlink on Unix; elsewhere a hard link (symlinks need a privilege on Windows), or a copy when the
    /// overlay is on another volume.
    pub(crate) fn link(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        let from = std::fs::canonicalize(from)?;
        let copied = std::cell::Cell::new(false);
        #[cfg(unix)]
        let make = |tmp: &Path| std::os::unix::fs::symlink(&from, tmp);
        #[cfg(not(unix))]
        let make = |tmp: &Path| {
            std::fs::hard_link(&from, tmp).or_else(|_| {
                copied.set(true);
                std::fs::copy(&from, tmp).map(drop)
            })
        };
        let placed = self.place(to, &make);
        self.copied |= copied.get();
        placed
    }
}

/// Builds in this process never overlap (two threads, or two tests, building the same folder would delete each other's tree).
static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());

static ACTIVE: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();

/// The `--mod <folder>` arguments of a command line, in order. A missing value, a path that does not exist and a path that is a file
/// are errors naming the path: a mod that silently loads nothing is the worst way to fail.
pub fn mod_args(args: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut mods = vec![];
    for i in (1..args.len()).filter(|&i| args[i] == "--mod") {
        let Some(path) = args.get(i + 1).filter(|p| !p.starts_with("--")) else {
            return Err("--mod takes the mod's folder".into());
        };
        let dir = PathBuf::from(path);
        if dir.is_file() {
            return Err(format!("--mod {path}: that is a file, not a mod folder"));
        }
        if !dir.is_dir() {
            return Err(format!(
                "--mod {path}: no such folder (a relative path is read from {})",
                std::env::current_dir().map_or_else(|_| ".".into(), |d| d.display().to_string())
            ));
        }
        mods.push(dir);
    }
    Ok(mods)
}

/// `--only-mod`: this launch loads the `--mod` folders and none of the player's installed mods (a mod editor play-testing one mod
/// must not see the others). The bundled `content/` overlay is the engine's own and always applies.
pub const ONLY_MOD: &str = "--only-mod";

/// The mods of this launch: `(installed mods to check `requires` against, mod folders to overlay in order)`. Normally the switched-on
/// installed mods (their `mods.json` order) and then the `--mod` folders; with `--only-mod` the installed list is dropped and only the
/// `--mod` folders remain. Pure: it never reads or writes `mods.json`, which belongs to the player. `--only-mod` without a `--mod`
/// is an error (a mistyped launch must not quietly run the bare game).
pub fn pick_mods(args: &[String], installed: Vec<Installed>, folders: Vec<PathBuf>) -> Result<(Vec<Installed>, Vec<PathBuf>), String> {
    if !args.iter().skip(1).any(|a| a == ONLY_MOD) {
        let dirs = installed.iter().filter(|m| m.enabled).map(|m| m.dir.clone()).chain(folders).collect();
        return Ok((installed, dirs));
    }
    if folders.is_empty() {
        return Err(format!("{ONLY_MOD} needs at least one --mod <folder>"));
    }
    Ok((vec![], folders))
}

/// Records this launch's mod folders (switched-on installed mods, then `--mod` folders, in overlay order). Set once, at startup.
pub fn set_active(dirs: Vec<PathBuf>) {
    let _ = ACTIVE.set(dirs);
}

/// The mod folders overlaid in this launch (empty before `set_active`, as in unit tests).
pub fn active() -> &'static [PathBuf] {
    ACTIVE.get().map_or(&[], Vec::as_slice)
}

/// Overlay file (canonical path) -> (the mod folder, the mod's own file) that provided it. A merged or extended file is a copy in the
/// overlay, so its path says nothing about where it came from; errors name the mod's file instead (`origin_of`).
static ORIGINS: std::sync::Mutex<BTreeMap<PathBuf, (PathBuf, PathBuf)>> = std::sync::Mutex::new(BTreeMap::new());

/// The mod folder and the mod's own file behind a file of a built overlay; `None` for a base file or one no overlay built here knows.
pub(crate) fn origin_of(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let key = std::fs::canonicalize(path).ok()?;
    ORIGINS.lock().ok()?.get(&key).cloned()
}

fn record_origin(overlay_file: &Path, dir: &Path, file: &Path) {
    let (Ok(key), Ok(mut all)) = (std::fs::canonicalize(overlay_file), ORIGINS.lock()) else { return };
    // Canonical like the key, so errors name the same path on every platform (Windows adds `\\?\` and expands short names).
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    all.insert(key, (canonical(dir), canonical(file)));
}

/// Forgets the origins of the files of the overlay at `root` (before it is rebuilt or deleted).
pub(crate) fn forget_overlay(root: &Path) {
    if let (Ok(old), Ok(mut all)) = (std::fs::canonicalize(root), ORIGINS.lock()) {
        all.retain(|k, _| !k.starts_with(&old));
    }
}

/// Objects merge key by key, anything else is replaced.
pub fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                merge(b.entry(k.clone()).or_insert(Value::Null), v)
            }
        }
        (b, o) => *b = o.clone(),
    }
}

/// The slot a JSON pointer names in `v`, walking object keys only (a missing key is created as `null`); `None` when the path meets a
/// non-object or is not a pointer. Part of the keyed merge (`merge_keyed`).
fn object_slot<'a>(v: &'a mut Value, ptr: &str) -> Option<&'a mut Value> {
    let rest = ptr.strip_prefix('/')?;
    let mut at = v;
    for token in rest.split('/') {
        let key = token.replace("~1", "/").replace("~0", "~");
        at = at.as_object_mut()?.entry(key).or_insert(Value::Null);
    }
    Some(at)
}

/// The list at `ptr` in the diff, taken out of it (so the plain merge leaves it alone); `Ok(None)` when the diff has none there.
fn take_list(diff: &mut Value, ptr: &str) -> Result<Option<Vec<Value>>, String> {
    let Some((parent, last)) = ptr.rsplit_once('/').filter(|(_, last)| !last.is_empty()) else {
        return Err(format!("merges '{ptr}': not a JSON pointer to a key (like \"/objects\")"));
    };
    let last = last.replace("~1", "/").replace("~0", "~");
    let mut at = &mut *diff;
    for token in parent.split('/').skip(1) {
        let key = token.replace("~1", "/").replace("~0", "~");
        at = match at.as_object_mut().and_then(|o| o.get_mut(&key)) {
            Some(next) => next,
            None => return Ok(None),
        };
    }
    match at.as_object_mut().and_then(|o| o.remove(&last)) {
        None => Ok(None),
        Some(Value::Array(list)) => Ok(Some(list)),
        Some(_) => Err(format!("merges '{ptr}': the file's value there is not a list")),
    }
}

/// The text a key value is matched by: strings, numbers and booleans only.
fn key_text(v: Option<&Value>) -> Option<String> {
    v.filter(|v| matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_))).map(Value::to_string)
}

/// Whether `object_slot(v, ptr)` would find a slot holding a list or nothing, without changing `v`.
fn list_slot_ok(v: &Value, ptr: &str) -> Result<(), &'static str> {
    let Some(rest) = ptr.strip_prefix('/') else { return Err("the file being extended has no object on that path") };
    let tokens: Vec<String> = rest.split('/').map(|t| t.replace("~1", "/").replace("~0", "~")).collect();
    let mut at = Some(v);
    for token in &tokens {
        let Some(o) = at.and_then(Value::as_object) else { return Err("the file being extended has no object on that path") };
        at = o.get(token);
    }
    match at {
        None | Some(Value::Null | Value::Array(_)) => Ok(()),
        Some(_) => Err("the file being extended has no list there"),
    }
}

/// Keyed merge (the `$remove` spelling is PROVISIONAL, docs/modding.md "Changing one entry of a list"): `entries` are matched to the base list at
/// `ptr` by the field `field`. A matching entry is deep-merged (`merge`) into the base entry; one the base has not is appended, in
/// order; `{"<field>": k, "$remove": true}` drops the base entry (a missing one adds a line to `warnings`). Base entries that are not
/// mentioned keep their place, and so do base entries no diff entry can name: one without the key, and ones that share a key (a
/// diff entry with that key is left out, with a warning). Errors (the whole file is then skipped, as for a bad `set`, and `base` is
/// left as it was): the base is not a list, no base entry has the key field, a diff entry is no object or has no key.
pub(crate) fn merge_keyed(base: &mut Value, ptr: &str, field: &str, entries: &[Value], warnings: &mut Vec<String>) -> Result<(), String> {
    let err = |m: String| format!("merges '{ptr}': {m}");
    // Every check first, so an error leaves `base` alone.
    list_slot_ok(base, ptr).map_err(|m| err(m.into()))?;
    let mut changes = Vec::with_capacity(entries.len());
    for (n, entry) in entries.iter().enumerate() {
        let Some(obj) = entry.as_object() else { return Err(err(format!("entry {n} is not an object"))) };
        let Some(k) = key_text(obj.get(field)) else { return Err(err(format!("entry {n} has no '{field}'"))) };
        changes.push((k, obj.get("$remove") == Some(&Value::Bool(true)), entry));
    }
    if let Some(Value::Array(list)) = base.pointer(ptr)
        && let Some(first) = list.first()
        && !list.iter().any(|e| key_text(e.get(field)).is_some())
    {
        let fields = first.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
        return Err(err(format!("no entry of the list being extended has '{field}' (unknown key field? the first entry's fields: {fields})")));
    }
    let slot = object_slot(base, ptr).expect("checked above");
    if slot.is_null() {
        *slot = Value::Array(vec![]);
    }
    let Value::Array(list) = slot else { unreachable!("checked above") };
    let mut items: Vec<Option<Value>> = std::mem::take(list).into_iter().map(Some).collect();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut shared: BTreeSet<String> = BTreeSet::new();
    for (i, e) in items.iter().flatten().enumerate() {
        if let Some(k) = key_text(e.get(field))
            && index.insert(k.clone(), i).is_some()
        {
            shared.insert(k);
        }
    }
    for k in &shared {
        index.remove(k);
    }
    for (k, remove, entry) in changes {
        if shared.contains(&k) {
            warnings.push(format!(
                "merges '{ptr}': {field} {k} is on more than one entry of the list being extended, so this entry is left out (\"merge\": {{\"{ptr}\": false}} replaces the list whole)"
            ));
            continue;
        }
        let mut change = entry.clone();
        if let Some(o) = change.as_object_mut() {
            o.remove("$remove");
        }
        match (index.get(&k).copied(), remove) {
            (Some(i), true) => {
                items[i] = None;
                index.remove(&k);
            }
            (None, true) => warnings.push(format!("merges '{ptr}': removes {field} {k}, which is not in the list being extended")),
            (Some(i), false) => merge(items[i].as_mut().expect("indexed entries are present"), &change),
            (None, false) => {
                index.insert(k, items.len());
                items.push(Some(change));
            }
        }
    }
    if let Some(Value::Array(out)) = object_slot(base, ptr) {
        *out = items.into_iter().flatten().collect();
    }
    Ok(())
}

/// The lists of a map or mission file whose entries have a stable key, merged by that key by default (PROVISIONAL, each from what the
/// loader reads: docs/modding.md "Changing one entry of a list"). `name` is the file's path inside the assets. Lists of other files,
/// and every list not named here (a ship's `engines`, a rule's `actions`), replace whole as before.
pub(crate) fn keyed_defaults(name: &str) -> &'static [(&'static str, &'static str)] {
    let parts: Vec<&str> = name.split('/').collect();
    match parts[..] {
        ["maps", _, "map.json"] => &[("/objects", "id"), ("/ships", "id"), ("/mines", "id"), ("/nebulae", "name"), ("/players", "name")],
        ["maps", _, "mission.json"] => &[("/ships", "id"), ("/rules", "name"), ("/points", "Name"), ("/tasks", "Name")],
        ["maps", _, "script.json"] => &[("/rules", "name")],
        _ => &[],
    }
}

/// The lists the `extends` file `diff` of `file` merges by key, as (pointer, key field, named in `merge`): the `keyed_defaults` it
/// holds that `explicit` (its `merge`) does not mention, then those `explicit` names with a field. Error: a `merge` value that is
/// neither a field name nor false.
fn keyed_lists_of(diff: &Value, explicit: &serde_json::Map<String, Value>, file: &str) -> Result<Vec<(String, String, bool)>, String> {
    let mut out = vec![];
    for (ptr, field) in keyed_defaults(file) {
        if !explicit.contains_key(*ptr) && diff.pointer(ptr).is_some_and(Value::is_array) {
            out.push((ptr.to_string(), field.to_string(), false));
        }
    }
    for (ptr, field) in explicit {
        if *field == Value::Bool(false) {
            continue;
        }
        let field =
            field.as_str().filter(|f| !f.is_empty()).ok_or_else(|| format!("merges '{ptr}': the key field must be a field name (a string), or false to replace the list"))?;
        out.push((ptr.clone(), field.to_string(), true));
    }
    Ok(out)
}

/// The pointers of the lists the `extends` file `doc` (with its `merge`, if any) of `file` merges by key; none when its `merge` is
/// misused (the overlay then skips the file).
pub(crate) fn keyed_pointers(doc: &Value, file: &str) -> Vec<String> {
    let explicit = doc.get("merge").and_then(Value::as_object).cloned().unwrap_or_default();
    keyed_lists_of(doc, &explicit, file).map(|l| l.into_iter().map(|(ptr, _, _)| ptr).collect()).unwrap_or_default()
}

/// What an `extends` file does to its parent: `diff` merged over `parent` (objects deep, everything else replaced), except the lists
/// of `keyed_defaults(file)` and those named by `"merge": {"<pointer>": "<key field>"}`, which merge by key (`merge_keyed`); then
/// `"set"`, then `"unset": ["<pointer>", ...]`, which removes those object keys (what a ship or entry inherits and should not have;
/// an optional addition to format 1, absent changes nothing; a pointer with nothing to remove is a warning). `"merge": {"<pointer>":
/// false}` makes a default list replace whole instead. `extends`, `merge`, `set` and `unset` are dropped from the result. Order: the
/// whole merge (keyed lists included) first, then `set`, so a `set` pointer counts the entries after the keyed merge, then `unset`.
/// A `ships/<id>/ship.json` that extends another class gets that class's kind keys it lacks (or holds as `null`) where they differ
/// from what its own id says (`scenario::ClassKind::fill`), and, with `root` (the asset tree the file is laid over), the `model` and
/// `geometry` keys that make its folder files follow `extends` ([`inherit_class_files`]); both after `set` and before `unset`.
/// Returns the result and the warnings.
pub(crate) fn extend(mut parent: Value, diff: &Value, file: &str, root: Option<&Path>) -> Result<(Value, Vec<String>), String> {
    // A class based on another is what that one is unless it says otherwise (`scenario::ClassKind`, step 2): the merged `ship.json`
    // gets the parent's resolved kind keys it does not set. A ship that extends its own id changes that class in place.
    let class = class_of(file).zip(diff["extends"].as_str()).filter(|(id, p)| id != p);
    let kind = class.map(|(id, p)| (id, crate::scenario::ClassKind::of(p, &parent)));
    // What the class's folder files need (`inherit_class_files`): the parent's keys and the keys the class's own document names.
    let before = serde_json::json!({"model": parent.get("model"), "scene": parent.get("scene")});
    let original = diff;
    let mut diff = diff.clone();
    // A `merge` that is not an object is not this feature: it stays data.
    let explicit = match diff.as_object_mut().filter(|o| o.get("merge").is_some_and(Value::is_object)).and_then(|o| o.remove("merge")) {
        Some(Value::Object(m)) => m,
        _ => Default::default(),
    };
    let mut lists = vec![];
    for (ptr, field, named) in keyed_lists_of(&diff, &explicit, file)? {
        match take_list(&mut diff, &ptr)? {
            Some(list) => lists.push((ptr, field, list)),
            None if named => return Err(format!("merges '{ptr}': the file has no list there")),
            None => {}
        }
    }
    merge(&mut parent, &diff);
    let obj = parent.as_object_mut().ok_or("the merged file is not a JSON object")?;
    obj.remove("extends");
    let set = obj.remove("set");
    // Like `merge`, an `unset` that is not a list of pointers is not this feature: it stays data.
    let unset = obj.get("unset").and_then(Value::as_array).filter(|l| l.iter().all(Value::is_string)).cloned();
    if unset.is_some() {
        obj.remove("unset");
    }
    let mut warnings = vec![];
    for (ptr, field, list) in lists {
        merge_keyed(&mut parent, &ptr, &field, &list, &mut warnings)?;
    }
    if let Some(Value::Object(set)) = set {
        for (ptr, value) in set {
            match parent.pointer_mut(&ptr) {
                Some(slot) => *slot = value,
                None => return Err(format!("sets '{ptr}', which does not exist")),
            }
        }
    }
    // Before `unset`, so `"unset": ["/kind"]` drops an inherited kind key too: the class then reads its own id.
    if let Some((id, kind)) = kind {
        kind.fill(id, &mut parent);
    }
    if let Some(((id, p), root)) = class.zip(root) {
        let own = |key: &str| original.get(key).is_some() || original["set"].get(format!("/{key}")).is_some();
        let gone = |key: &str| unset.iter().flatten().any(|u| u.as_str() == Some(&format!("/{key}")));
        inherit_class_files(root, id, p, &before, &own, &gone, &mut parent);
    }
    for ptr in unset.into_iter().flatten().filter_map(|p| p.as_str().map(String::from)) {
        if let Some(w) = unset_key(&mut parent, &ptr) {
            warnings.push(w);
        }
    }
    // A HUD layout's edits by widget id (docs/hud-layout.md "Changing another layout"): an edit that cannot apply is left out.
    if file.starts_with("data/hud/") && parent.get("edits").is_some() {
        let mut r = crate::hud_layout::Report::default();
        crate::hud_layout::apply_edits(&mut parent, false, &mut r);
        warnings.extend(r.problems.into_iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)));
    }
    Ok((parent, warnings))
}

/// A class's folder files follow `extends`: what the merged `ship` of class `id`, which extends class `p`, gets so that the loader,
/// which reads only the class's own folder or the one a key names, finds them in its own folder, else the nearest ancestor's.
/// `before` is `p`'s merged file (only its `model` and `scene` are read); `own(key)` says the class's document writes the key (at the
/// top or through `set`), `gone(key)` that its `unset` removes it next. Files are looked up in `root`.
///
/// - A class that neither writes nor unsets `model` draws a model of its own when it has a `ships/<id>/model.glb` or writes a `scene`
///   other than `p`'s (a scenery class made from a ship class keeps its scene; PROVISIONAL: so a ship copy that only changes its
///   fleet screen scene gets no model of its parent's): a `model` key it inherits is dropped. Else it gets `"model": p` when it has no
///   `model` key and `ships/<p>/model.glb` exists.
/// - A class that neither writes nor unsets `geometry` reads layers of its own when it has a `ships/<id>/geometry.json` or is not
///   drawn with `p`'s model (a class with a model of its own derives its layers from it): a `geometry` key it inherits is dropped.
///   Else it gets `"geometry": p` when it has no `geometry` key and `ships/<p>/geometry.json` exists.
///
/// A key `p`'s merged file has (its own, or one written here when `p` was laid) is merged in already, so a chain needs nothing more,
/// and a file in the class's own folder wins over it.
fn inherit_class_files(root: &Path, id: &str, p: &str, before: &Value, own: &dyn Fn(&str) -> bool, gone: &dyn Fn(&str) -> bool, ship: &mut Value) {
    let has = |class: &str, file: &str| root.join("ships").join(class).join(file).is_file();
    let Some(o) = ship.as_object_mut() else { return };
    let missing = |o: &serde_json::Map<String, Value>, key: &str| !o.get(key).is_some_and(Value::is_string);
    let mine = |key: &str| own(key) || gone(key);
    let own_scene = own("scene") && !gone("scene") && o.get("scene") != before.get("scene");
    if !mine("model") {
        if has(id, "model.glb") || own_scene {
            o.remove("model");
        } else if missing(o, "model") && has(p, "model.glb") {
            o.insert("model".into(), p.into());
        }
    }
    // Drawn with the parent's model: the same `model` key once `unset` is done, or neither has one and the class has no model.glb or
    // scene of its own.
    let parent_model = before.get("model").and_then(Value::as_str).map(String::from).or_else(|| has(p, "model.glb").then(|| p.to_string()));
    let model = o.get("model").and_then(Value::as_str).filter(|_| !gone("model")).map(String::from);
    let drawn_as_parent = model == parent_model && (model.is_some() || !has(id, "model.glb") && !own_scene);
    if !mine("geometry") {
        if has(id, "geometry.json") || !drawn_as_parent {
            o.remove("geometry");
        } else if missing(o, "geometry") && has(p, "geometry.json") {
            o.insert("geometry".into(), p.into());
        }
    }
}

/// Removes the object key the JSON pointer `ptr` names from `doc` (an `unset` entry of an `extends` file); the warning when there is
/// none to remove (the parent no longer has it, a list entry, not a pointer): the file still loads.
fn unset_key(doc: &mut Value, ptr: &str) -> Option<String> {
    let removed = ptr.rsplit_once('/').filter(|_| ptr.starts_with('/')).and_then(|(parent, last)| {
        let key = last.replace("~1", "/").replace("~0", "~");
        doc.pointer_mut(parent)?.as_object_mut()?.remove(&key)
    });
    removed.is_none().then(|| format!("unsets '{ptr}', which is no key of an object here: nothing removed"))
}

/// The file-format version of `mod.json` and of the mod layout this engine reads. A `mod.json` without `format` is version 1.
pub const MOD_FORMAT: u32 = 1;

/// The top folders of an asset tree the game reads files from: a mod's files lie at the same paths as the imported game's, so these
/// are the folders a mod's files go in (besides `mod.json`). Taken from what the engine loads: `data`, `fx`, `hud`, `maps`, `menu`,
/// `models`, `ships`, `sound` and `voice` of the import, the decals and flags it draws, `content/`'s `fonts`, and a graphics mod's
/// `shaders` and `textures`. A file in any other top folder is laid over the import too, but nothing reads it.
pub const MOD_FOLDERS: [&str; 14] = ["data", "decals", "flags", "fonts", "fx", "hud", "maps", "menu", "models", "shaders", "ships", "sound", "textures", "voice"];

/// `mod.json` (docs/modding.md "Sharing a mod"). Every field is read leniently: a value of the wrong type counts as absent, and
/// unknown keys are allowed and ignored, so a hand-written file never stops a mod from loading.
#[derive(Clone, Debug, Default, serde::Deserialize, schemars::JsonSchema)]
#[schemars(title = "mod.json")]
pub struct ModJson {
    /// Editor hint: the schema this file follows. Ignored by the loader.
    #[serde(rename = "$schema", default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Schema")]
    pub schema: Option<String>,
    /// The mod's id, which `mods.json` and other mods' `requires` use. Default: the folder name.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Id")]
    pub id: Option<String>,
    /// The name shown in the Mods screen. Default: the id.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Name")]
    pub name: Option<String>,
    /// The mod's own version, shown in the Mods screen.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Version")]
    pub version: Option<String>,
    /// A line shown in the Mods screen.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Description", extend("x-multiline" = true))]
    pub description: Option<String>,
    /// The Mods screen's filter (`Ships`, `Visuals`, ...). Default `Other`.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Category")]
    pub category: Option<String>,
    /// The order of a mod campaign's missions (map ids); missions not listed follow, by id.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Mission order")]
    pub missions: Option<Vec<String>>,
    /// Bundled mods only: on until the player switches it off. Ignored in user mods.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "On by default")]
    pub default: Option<bool>,
    /// The mod file-format version (an integer). The engine reads format 1; absent means 1.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Format")]
    pub format: Option<u32>,
    /// The oldest engine version the mod was made for, as `"x.y.z"`. A newer requirement logs a warning naming the mod; the mod still loads.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Engine version")]
    pub game_version: Option<String>,
    /// Ids of mods this one needs. A missing or switched-off one logs a warning naming both; the mod still loads.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Requires")]
    pub requires: Option<Vec<String>>,
}

/// `x.y.z` (missing parts are 0, a leading `v` and anything after `-` or `+` are ignored) as numbers; `None` when it is not a version.
pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let core = text.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        match parts.next() {
            Some(p) => *slot = p.trim().parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(out)
}

/// The schema of `mod.json`.
pub fn schema() -> Value {
    serde_json::to_value(schemars::SchemaGenerator::default().into_root_schema_for::<ModJson>()).expect("schema is JSON")
}

/// A mod folder found in `<user dir>/mods/`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `mod.json` `category` ("Ships", "Visuals", ...); "Other" when absent.
    pub category: String,
    pub dir: PathBuf,
    pub enabled: bool,
    /// A bundled mod whose `mod.json` has `"default": true`: on until the player switches it off.
    pub default: bool,
    /// `mod.json` `format` (1 when absent).
    pub format: u32,
    /// `mod.json` `game_version`: the oldest engine version the mod asks for (empty when absent).
    pub game_version: String,
    /// `mod.json` `requires`: ids of the mods this one needs.
    pub requires: Vec<String>,
}

impl Installed {
    /// Warnings about this mod's `game_version` and `format` against this engine, and about `requires` against the other `mods`
    /// (only switched-on ones count). Nothing here stops a mod from loading.
    pub fn warnings(&self, mods: &[Installed], engine: &str) -> Vec<String> {
        let mut out = vec![];
        let label = format!("mod {:?}", self.id);
        if !self.game_version.is_empty() {
            match (parse_version(&self.game_version), parse_version(engine)) {
                (Some(want), Some(have)) if want > have => out.push(format!("{label} asks for OpenProcyon {} or newer; this is {engine}, so it may not work", self.game_version)),
                (None, _) => out.push(format!("{label}: game_version {:?} is not a version like \"0.2.0\"; ignored", self.game_version)),
                _ => {}
            }
        }
        if self.format > MOD_FORMAT {
            out.push(format!("{label} is mod format {}; this engine reads format {MOD_FORMAT}, so some of it may be ignored", self.format));
        }
        for need in &self.requires {
            match mods.iter().find(|m| m.id == *need) {
                None => out.push(format!("{label} requires mod {need:?}, which is not installed")),
                Some(m) if !m.enabled => out.push(format!("{label} requires mod {need:?}, which is installed but switched off")),
                Some(_) => {}
            }
        }
        out
    }
}

/// Mods are installed by unzipping into this folder; `mods.json` beside it (`{"enabled": ["id", ...], "disabled": ["id", ...]}`, load order,
/// later wins) lists the ones that are on. A mod never listed stays off, so dropping a folder in changes nothing until the player enables it;
/// only a bundled mod marked `"default": true` starts on, and `disabled` remembers that the player switched it off.
pub fn mods_dir() -> Option<PathBuf> {
    Some(crate::campaign::user_dir()?.join("mods"))
}

/// Every mod folder in `<user>/mods/` and in `bundled` (the `mods/` that ships with the game; a user folder of the same id wins), with
/// its `mod.json` (`id` defaults to the folder name, `name` to the id). Enabled ones first in `mods.json` order, the rest by id.
pub fn installed_in(user: &Path, bundled: Option<&Path>) -> Vec<Installed> {
    let saved = read(&user.join("mods.json")).unwrap_or_default();
    let list = |k: &str| -> Vec<String> { serde_json::from_value(saved[k].clone()).unwrap_or_default() };
    let (on, off) = (list("enabled"), list("disabled"));
    let mut found: Vec<Installed> = vec![];
    for (dir, is_bundled) in [(Some(user.join("mods")), false), (bundled.map(Path::to_path_buf), true)] {
        let Some(dir) = dir else { continue };
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
            let meta: ModJson = read(&e.path().join("mod.json")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
            let text = |v: &Option<String>| v.clone().unwrap_or_default();
            let id = meta.id.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| e.file_name().to_string_lossy().into_owned());
            if found.iter().any(|m| m.id == id) {
                continue;
            }
            let name = meta.name.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone());
            let category = meta.category.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "Other".into());
            let default = is_bundled && meta.default == Some(true);
            let enabled = on.contains(&id) || (default && !off.contains(&id));
            found.push(Installed {
                enabled,
                default,
                id,
                name,
                version: text(&meta.version),
                description: text(&meta.description),
                category,
                dir: e.path(),
                format: meta.format.unwrap_or(MOD_FORMAT),
                game_version: text(&meta.game_version),
                requires: meta.requires.clone().unwrap_or_default(),
            });
        }
    }
    found.sort_by_key(|m| (on.iter().position(|i| *i == m.id).unwrap_or(usize::MAX), m.id.clone()));
    found
}

/// Prints the `game_version` / `format` / `requires` warnings of the switched-on mods (`Installed::warnings`) to stderr, one line each.
/// `folders` are the `--mod` folders: they count as installed and on for `requires` (by folder name, or the `id` of their `mod.json`).
pub fn log_warnings(all: &[Installed], folders: &[PathBuf]) {
    let mut every = all.to_vec();
    for dir in folders {
        let meta: ModJson = read(&dir.join("mod.json")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        let id = meta.id.filter(|s| !s.is_empty()).unwrap_or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        if !every.iter().any(|m| m.id == id && m.enabled) {
            every.push(Installed {
                enabled: true,
                id,
                format: meta.format.unwrap_or(MOD_FORMAT),
                game_version: meta.game_version.unwrap_or_default(),
                requires: meta.requires.unwrap_or_default(),
                ..Installed::default()
            });
        }
    }
    for m in every.iter().filter(|m| m.enabled) {
        for w in m.warnings(&every, crate::authoring::ENGINE_VERSION) {
            eprintln!("warning: {w}");
        }
    }
}

pub fn installed(bundled: Option<&Path>) -> Vec<Installed> {
    crate::campaign::user_dir().map(|d| installed_in(&d, bundled)).unwrap_or_else(|| installed_in(Path::new(""), bundled))
}

/// What the mod folder `dir` replaces whole when it loads, as keys two mods can share: where two switched-on mods share one, the later
/// one's copy is used. A replaced file (`MergeRule::Replaced`) is its `/`-separated path in lower case (Windows paths ignore case); a
/// texture override is `texture <key>`, the texture it replaces whatever its file name's case. Merged files and `extends` files combine
/// with the layers below them, and the files at the top of the folder (`LICENSE`, a readme) are no asset, so all of those are left
/// out. Read quietly: a file that does not parse is the overlay's to report when the mod loads. Empty for a folder that does not read.
pub fn replaced_files(dir: &Path) -> std::collections::BTreeSet<String> {
    let (mut files, mut links) = (vec![], vec![]);
    if !dir.as_os_str().is_empty() {
        walk_mod(dir, Path::new(""), &mut files, &mut links);
    }
    files
        .into_iter()
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .filter(|rel| rel.contains('/'))
        .filter_map(|rel| {
            let doc = if rel.ends_with(".json") { std::fs::read(dir.join(&rel)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) } else { None };
            match merge_rule(&rel, doc.as_ref()) {
                MergeRule::Texture => texture_override(Path::new(&rel)).map(|key| format!("texture {key}")),
                MergeRule::Replaced => Some(rel.to_lowercase()),
                _ => None,
            }
        })
        .collect()
}

/// Writes `mods.json` from the list's enabled mods, in list order, and the default mods switched off.
pub fn save_enabled_in(dir: &Path, mods: &[Installed]) {
    let ids = |keep: fn(&Installed) -> bool| -> Vec<&str> { mods.iter().filter(|m| keep(m)).map(|m| m.id.as_str()).collect() };
    let (on, off) = (ids(|m| m.enabled), ids(|m| m.default && !m.enabled));
    let _ = std::fs::create_dir_all(dir);
    let json = serde_json::json!({ "enabled": on, "disabled": off });
    if let Err(e) = std::fs::write(dir.join("mods.json"), serde_json::to_string_pretty(&json).unwrap_or_default()) {
        eprintln!("could not save mods.json: {e}");
    }
}

/// Object files that mods add keys to instead of replacing: the one list (`render/mod.rs` reads the two render files it names,
/// `docs/modding.md` lists them all; a test keeps the doc in step).
pub const MERGED: &[&str] = &[
    "hud/scales.json",
    "data/collision.json",
    "data/docks.json",
    "data/scenery.json",
    "data/crew_nodes.json",
    "data/boarding.json",
    crate::data::lamps::SCENERY_LIGHTS,
    "data/weapons/guns.json",
    "data/weapons/bullets.json",
    "data/ai/weapons.json",
    "menu/strings.json",
    crate::render::SKIES,
    crate::render::NEBULAE,
];

/// The [`MERGED`] tables keyed by ship class (a map object's `type`): the one list (`authoring::class_tables`). A class that `extends`
/// another and has no entry of its own in one of them gets its parent's, through the chain (`inherit_class_tables`).
pub const CLASS_TABLES: &[&str] =
    &["data/collision.json", "data/docks.json", "data/scenery.json", "data/crew_nodes.json", "data/boarding.json", crate::data::lamps::SCENERY_LIGHTS];

/// The class whose `ship.json` the overlay path `rel` (`/` separators) is: `ships/<id>/ship.json`.
fn class_of(rel: &str) -> Option<&str> {
    match rel.split('/').collect::<Vec<_>>()[..] {
        ["ships", id, "ship.json"] => Some(id),
        _ => None,
    }
}

/// Gives each class of `parents` (class -> the class its `ship.json` extends, the last layer's word) that has no entry of its own in a
/// table of [`CLASS_TABLES`] the entry of its nearest ancestor that has one (a `null` entry counts as one: it stops the chain).
/// Run once every mod is laid, so a parent's entry from any layer is seen. A table `keep` leaves out, or that the overlay has not, is
/// left alone.
fn inherit_class_tables(out: &mut Writer, root: &Path, parents: &BTreeMap<String, String>, keep: Option<&dyn Fn(&Path) -> bool>) {
    if parents.is_empty() {
        return;
    }
    for rel in CLASS_TABLES.iter().filter(|rel| keep.is_none_or(|k| k(Path::new(rel)))) {
        let path = root.join(rel);
        let Some(Value::Object(mut table)) = path.is_file().then(|| read(&path)).flatten() else { continue };
        // At most as many steps as there are classes, so a circle (the overlay breaks it, `--check-mod` reports it) ends.
        let ancestor = |class: &String| std::iter::successors(parents.get(class), |p| parents.get(*p)).take(parents.len()).find_map(|p| table.get(p).cloned());
        let inherited: Vec<(String, Value)> = parents.keys().filter(|c| !table.contains_key(*c)).filter_map(|c| Some((c.clone(), ancestor(c)?))).collect();
        let changed = !inherited.is_empty();
        table.extend(inherited);
        if changed && let Err(e) = serde_json::to_vec(&table).map_err(io::Error::other).and_then(|b| out.write(&path, &b)) {
            eprintln!("warning: mod overlay: cannot write {rel}: {e}");
        }
    }
}

fn read(p: &Path) -> Option<Value> {
    crate::data::try_json(p)
}

/// What one mod file did to the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    /// `mod.json`: metadata only.
    Meta,
    /// A plain file put in place: an override when the overlay already had one, else a new file (the caller tells which).
    Placed,
    /// Keys merged into a `MERGED` object file.
    Merged,
    /// Deep-merged over its `extends` parent.
    Extends,
}

/// One mod layer's part in the overlay: counts per category come from the lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModEntry {
    pub name: String,
    pub version: String,
    pub dir: PathBuf,
    pub overrides: Vec<String>,
    pub merged: Vec<String>,
    pub extends: Vec<String>,
    pub added: Vec<String>,
    /// `textures/<name>.png` files: retail textures this mod replaces by name (not placed as files; they are written into models).
    pub textures: Vec<String>,
    /// The `textures` files that won over earlier mods' but that no model of the overlay uses (a typo, as a rule).
    pub unused_textures: Vec<String>,
    /// (file, why): the same error text the loader reports, so a mod author sees one wording.
    pub skipped: Vec<(String, String)>,
    /// (file, why): a file that applied with something to look at (a keyed `$remove` of an entry the list has not).
    pub warnings: Vec<(String, String)>,
}

/// What `overlay` did, as data: which mods loaded and what each did to which file. `log` prints it; a mod screen can read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModReport {
    pub mods: Vec<ModEntry>,
}

/// Files listed per category before "+K more".
const REPORT_LIST: usize = 8;

impl ModReport {
    /// Drops the entry for `dir` (the game's own `content/` layer) unless it skipped something, which the player or developer must see.
    pub fn without(mut self, dir: &Path) -> Self {
        self.mods.retain(|m| m.dir != dir || !m.skipped.is_empty() || !m.warnings.is_empty() || !m.unused_textures.is_empty());
        self
    }

    /// The report as log lines: one short line with no mods, else a block per mod with counts and up to `REPORT_LIST` files per category.
    pub fn lines(&self) -> Vec<String> {
        if self.mods.is_empty() {
            return vec!["mods: none (vanilla)".into()];
        }
        let list = |names: &[String]| -> String {
            let mut s = names.iter().take(REPORT_LIST).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > REPORT_LIST {
                s += &format!(", +{} more", names.len() - REPORT_LIST);
            }
            s
        };
        let mut out = vec![format!("mods: {} loaded", self.mods.len())];
        for m in &self.mods {
            let version = if m.version.is_empty() { String::new() } else { format!(" {}", m.version) };
            out.push(format!("  {}{version} ({})", m.name, m.dir.display()));
            for (label, files) in [("overrides", &m.overrides), ("merges", &m.merged), ("extends", &m.extends), ("adds", &m.added), ("texture overrides", &m.textures)] {
                if !files.is_empty() {
                    out.push(format!("    {label} {}: {}", files.len(), list(files)));
                }
            }
            if !m.unused_textures.is_empty() {
                out.push(format!("    warning: no model uses {} texture override(s), check the names: {}", m.unused_textures.len(), list(&m.unused_textures)));
            }
            for (f, why) in &m.warnings {
                out.push(format!("    warning: {f}: {why}"));
            }
            if !m.skipped.is_empty() {
                out.push(format!("    skipped {}:", m.skipped.len()));
                for (f, why) in m.skipped.iter().take(REPORT_LIST) {
                    out.push(format!("      {f}: {why}"));
                }
                if m.skipped.len() > REPORT_LIST {
                    out.push(format!("      +{} more", m.skipped.len() - REPORT_LIST));
                }
            }
        }
        out
    }

    pub fn log(&self) {
        for l in self.lines() {
            eprintln!("{l}");
        }
    }
}

/// Marks a `PROCYON_OVERLAY` folder as one the game built, and so may delete and rebuild.
const OVERLAY_MARK: &str = ".openprocyon-overlay";

/// True when the game may delete `dir` to rebuild an overlay there: missing, empty (but for the lock of a build that stopped before
/// it placed anything, `lock_overlay`), or marked as an overlay it built earlier.
fn disposable(dir: &Path) -> bool {
    dir.join(OVERLAY_MARK).exists() || std::fs::read_dir(dir).map_or(true, |mut d| d.all(|e| e.is_ok_and(|e| e.file_name() == OVERLAY_LOCK)))
}

/// Builds the overlay and returns its root; with no mods returns `base` unchanged. `own`: a folder of the launch's own
/// (PROCYON_OVERLAY, read by the caller: the tools give each checkout and each parallel run one, so runs sharing an import do not
/// rebuild each other's tree); else `<base>/../local/overlay`.
pub fn overlay(base: &Path, mods: &[PathBuf], own: Option<PathBuf>) -> PathBuf {
    let (root, report) = overlay_report(base, mods, own);
    report.log();
    root
}

/// `overlay` that returns what it did instead of printing it.
pub fn overlay_report(base: &Path, mods: &[PathBuf], own: Option<PathBuf>) -> (PathBuf, ModReport) {
    if mods.is_empty() {
        return (base.to_path_buf(), ModReport::default());
    }
    if let Some(dir) = &own {
        assert!(disposable(dir), "PROCYON_OVERLAY {} holds files that are not an overlay; refusing to delete it", dir.display());
    }
    let root = own.clone().unwrap_or_else(|| base.join("../local/overlay"));
    match build_overlay(base, mods, &root, own.is_some(), None) {
        Ok(report) => (root, report),
        Err(e) => {
            eprintln!("error: {e}; starting without mods");
            (base.to_path_buf(), ModReport::default())
        }
    }
}

/// Builds the overlay of `mods` over `base` into `out`, a folder the caller chose (a tool's own scratch folder, so it never touches the
/// game's shared `local/overlay`, #136). `out` must be missing, empty or an overlay built earlier, else an error and nothing is
/// deleted; an overlay built earlier over the same, unchanged base is reused (see `build_overlay`). With no mods nothing is built (the
/// base is the root). See `authoring::overlay_into`.
pub fn overlay_into(base: &Path, mods: &[PathBuf], out: &Path) -> Result<ModReport, String> {
    if mods.is_empty() {
        return Ok(ModReport::default());
    }
    if !disposable(out) {
        return Err(format!("{} holds files that are not an overlay; refusing to delete it", out.display()));
    }
    build_overlay(base, mods, out, true, None)
}

/// `overlay_into` of only the files `keep` takes (paths relative to the base or the mod): a partial tree, quick to build, for a
/// tool that reads a few folders of it (the Mods screen's gameplay check reads what the simulation reads, `net::digest::sim_path`).
pub fn overlay_some_into(base: &Path, mods: &[PathBuf], out: &Path, keep: &dyn Fn(&Path) -> bool) -> Result<ModReport, String> {
    if !disposable(out) {
        return Err(format!("{} holds files that are not an overlay; refusing to delete it", out.display()));
    }
    build_overlay(base, mods, out, true, Some(keep))
}

/// In a built overlay: what it was built over and which files the mods placed, so the next build over the same base can keep the
/// base links and only undo and redo the mods' files (`build_overlay`).
const OVERLAY_STATE: &str = ".openprocyon-overlay-state";

/// The base's files and a stamp of them: their paths, sizes and modification times (one listing, no file is opened). A base that
/// is imported again, or edited, gets another stamp.
fn base_listing(base: &Path) -> (Vec<PathBuf>, String) {
    use std::hash::{Hash, Hasher};
    fn go(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>, h: &mut std::hash::DefaultHasher) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let r = rel.join(e.file_name());
            r.hash(h);
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                // Not a folder's time: NTFS updates the copy of it in the parent's listing late. Its files and their names say enough.
                go(&e.path(), &r, out, h);
            } else {
                // From the folder listing (on Windows it costs nothing more); a hard-linked file is stamped by its own name in the base.
                // A symlink is stamped by the file it points to, which is what the overlay links (`Writer::link` resolves it).
                let meta = if e.file_type().is_ok_and(|t| t.is_symlink()) { std::fs::metadata(e.path()) } else { e.metadata() };
                if let Ok(m) = meta {
                    m.len().hash(h);
                    m.modified().ok().hash(h);
                }
                out.push(r);
            }
        }
    }
    let mut h = std::hash::DefaultHasher::new();
    let mut files = vec![];
    go(base, Path::new(""), &mut files, &mut h);
    (files, format!("{:016x}", h.finish()))
}

/// The state file of an overlay: the base it was built over (resolved) and its stamp, then the files the mods placed, relative to
/// the overlay, one per line.
fn state_text(base: &Path, stamp: &str, placed: &[PathBuf]) -> String {
    let mut text = format!("1\n{}\n{stamp}\n", base.display());
    for p in placed {
        text.push_str(&p.to_string_lossy().replace('\\', "/"));
        text.push('\n');
    }
    text
}

/// The files the mods placed in the overlay at `root`, read from its state file, when it was built over `base` with `stamp`. A path
/// that is not plain names (`..`, a drive, a root) makes the whole file unusable: the overlay is then built whole.
fn reusable(root: &Path, base: &Path, stamp: &str) -> Option<Vec<PathBuf>> {
    let text = std::fs::read_to_string(root.join(OVERLAY_STATE)).ok()?;
    let mut lines = text.lines();
    let head = (lines.next()?, lines.next()?, lines.next()?);
    let plain = |p: &Path| p.components().next().is_some() && p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let placed: Vec<PathBuf> = lines.map(PathBuf::from).collect();
    (head == ("1", &*base.display().to_string(), stamp) && placed.iter().all(|p| plain(p))).then_some(placed)
}

/// The lock file in an overlay (`lock_overlay`); a whole rebuild keeps it (`empty_overlay`).
const OVERLAY_LOCK: &str = ".openprocyon-overlay-lock";

/// Locks the overlay at `root` against other processes building it (#136: game instances share `local/overlay`) until the file is
/// dropped. The lock file is in the overlay, so nothing is written beside the folder the caller chose. `None` when it cannot be
/// made; the build goes on.
fn lock_overlay(root: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(root).ok()?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(root.join(OVERLAY_LOCK)).ok()?;
    file.lock().ok()?;
    Some(file)
}

/// Removes everything in the overlay at `root` but its lock file, which this build holds (a held file cannot be deleted on Windows).
/// A link in it is removed, never what it points to.
fn empty_overlay(root: &Path) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if e.file_name() == OVERLAY_LOCK {
            continue;
        }
        let _ = if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) };
    }
}

/// Puts back what the mods placed in a reused overlay: a base file's link again, else nothing (with the folders it made). False when
/// any of them could not be undone (a file in use, a folder in its place): the overlay is then built whole.
fn undo_placed(out: &mut Writer, root: &Path, base: &Path, files: &[PathBuf], placed: &[PathBuf]) -> bool {
    let in_base: HashSet<&PathBuf> = files.iter().collect();
    let mut all = true;
    for rel in placed {
        let to = root.join(rel);
        if in_base.contains(rel) {
            all &= out.link(&base.join(rel), &to).is_ok();
            continue;
        }
        if !to.parent().is_some_and(|d| out.inside(d).is_ok()) {
            all = false;
            continue;
        }
        match std::fs::remove_file(&to) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound && std::fs::symlink_metadata(&to).is_err() => {}
            Err(_) => {
                all = false;
                continue;
            }
        }
        // The folders a mod's new file needed go with it, so no empty `ships/<id>/` is left.
        for dir in to.ancestors().skip(1).take_while(|d| d.starts_with(root) && *d != root) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
    }
    all
}

/// The shared core: makes `root` base links plus the mods' files, those `keep` takes (`None`: all). `marked` writes the overlay mark
/// (a folder the caller chose). A bad mod file is reported as skipped; only a root that cannot be made is an error.
///
/// Linking every base file is slow (thousands of files; on Windows each hard link takes a millisecond or more), so a whole overlay
/// built earlier over the same base, whose stamp (`base_listing`) has not changed, is reused: the files the mods placed then are put
/// back to the base's link (or removed), and the mods are laid down again. Anything else (a partial overlay, a changed base, a
/// build that did not finish, a base file that had to be copied, a mod file that could not be undone) rebuilds the folder whole.
/// Builds of one folder never overlap, in this process (`BUILDING`) or across processes (`lock_overlay`).
fn build_overlay(base: &Path, mods: &[PathBuf], root: &Path, marked: bool, keep: Option<&dyn Fn(&Path) -> bool>) -> Result<ModReport, String> {
    let _one_at_a_time = BUILDING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _no_other_process = lock_overlay(root);
    let mut report = ModReport::default();
    forget_overlay(root);
    let cannot = |e: io::Error| format!("cannot make the mod overlay {}: {e}", root.display());
    let (mut files, stamp) = base_listing(base);
    let canonical_base = std::fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    let mut reuse = keep.is_none().then(|| reusable(root, &canonical_base, &stamp)).flatten();
    // Gone before anything changes: a build that stops half way is not reused.
    let _ = std::fs::remove_file(root.join(OVERLAY_STATE));
    // The folder, emptied first unless it is reused, and resolved, so every path below is the overlay's own and not, say,
    // `assets/../local/overlay/...`.
    let prepare = |whole: bool| -> Result<(PathBuf, Writer), String> {
        if whole {
            empty_overlay(root);
        }
        std::fs::create_dir_all(root).map_err(cannot)?;
        if marked {
            std::fs::write(root.join(OVERLAY_MARK), "").map_err(cannot)?;
        }
        let resolved = std::fs::canonicalize(root).map_err(cannot)?;
        let out = Writer::new(&resolved).map_err(cannot)?;
        Ok((resolved, out))
    };
    let (mut resolved, mut out) = prepare(reuse.is_none())?;
    if let Some(keep) = keep {
        files.retain(|rel| keep(rel));
    }
    if let Some(placed) = &reuse
        && !undo_placed(&mut out, &resolved, base, &files, placed)
    {
        eprintln!("warning: mod overlay: a file of the last build could not be undone; building {} whole", root.display());
        reuse = None;
        (resolved, out) = prepare(true)?;
    }
    let root = &resolved;
    if reuse.is_none() {
        for rel in &files {
            if let Err(e) = out.link(&base.join(rel), &root.join(rel)) {
                eprintln!("warning: mod overlay: cannot place {}: {e}", rel.display());
            }
        }
    }
    // A base file that cannot be linked (another volume) is copied, and a copy does not follow the base: such an overlay is not reused.
    let copied = out.copied;
    out.placed.clear();
    // Retail texture key -> the PNG bytes, and who gave them (index of the mod in the report, its file); a later mod replaces an earlier one.
    let mut images: HashMap<String, Vec<u8>> = HashMap::new();
    let mut owners: HashMap<String, (usize, String)> = HashMap::new();
    let mut models: BTreeSet<PathBuf> = files.iter().filter(|r| is_model(r)).cloned().collect();
    let mut parents: BTreeMap<String, String> = BTreeMap::new();
    for m in mods {
        let modname = m.file_name().map_or_else(|| m.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        let mut entry = ModEntry { name: modname.clone(), dir: m.clone(), ..Default::default() };
        let (mut mf, mut links) = (vec![], vec![]);
        walk_mod(m, Path::new(""), &mut mf, &mut links);
        mf.retain(|rel| keep.is_none_or(|k| k(rel)) || rel == Path::new("mod.json"));
        for rel in links.iter().filter(|rel| keep.is_none_or(|k| k(rel))) {
            entry.skipped.push((rel.to_string_lossy().replace('\\', "/"), LINK_SKIPPED.into()));
        }
        // A JSON file that does not parse is skipped with one error line naming file and mod (the base file stays); the
        // rest of the mod still loads. Parsed once here: extends detection and the merge below reuse it.
        let mut docs: HashMap<PathBuf, Value> = HashMap::new();
        mf.retain(|rel| {
            if rel.extension().is_none_or(|e| e != "json") {
                return true;
            }
            match crate::data::load_as::<Value>(&m.join(rel), Some(&modname)) {
                Ok(v) => {
                    docs.insert(rel.clone(), v);
                    true
                }
                Err(e) => {
                    entry.skipped.push((rel.to_string_lossy().replace('\\', "/"), e.to_string()));
                    false
                }
            }
        });
        // Files that extend another go last, after the files they extend in this mod (`extends_order`), so they see sibling mod
        // files, not only the base; a class's `ship.json` after every other one, so the folder files it looks for
        // (`inherit_class_files`) are laid, even a `geometry.json` that extends another.
        mf.sort();
        mf.retain(|rel| {
            let Some(k) = texture_override(rel) else { return true };
            let name = rel.to_string_lossy().replace('\\', "/");
            match std::fs::read(m.join(rel)) {
                Ok(png) if png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() > 26 => {
                    entry.textures.push(name.clone());
                    owners.insert(k.clone(), (report.mods.len(), name));
                    images.insert(k, png);
                }
                Ok(_) => entry.skipped.push((name, "not a PNG picture".into())),
                Err(e) => entry.skipped.push((name, format!("cannot read: {e}"))),
            }
            false
        });
        models.extend(mf.iter().filter(|r| is_model(r)).cloned());
        mf.sort_by_key(|r| docs.get(r).is_some_and(|v| v.get("extends").is_some()).then(|| class_of(&r.to_string_lossy().replace('\\', "/")).is_some()));
        extends_order(&mut mf, &docs);
        for rel in mf {
            let (from, to) = (m.join(&rel), root.join(&rel));
            let name = rel.to_string_lossy().replace('\\', "/");
            let existed = to.exists();
            let mut warned = vec![];
            let applied = apply_file(&mut out, &name, &from, &to, base, docs.get(&rel), &mut warned);
            entry.warnings.extend(warned.into_iter().map(|w| (name.clone(), w)));
            // Which class a class's ship.json now extends, for the tables (`inherit_class_tables`): a whole file extends none.
            if let Some(id) = class_of(&name) {
                match (&applied, docs.get(&rel).and_then(|d| d["extends"].as_str())) {
                    (Ok(Applied::Extends), Some(parent)) if parent != id => {
                        parents.insert(id.to_string(), parent.to_string());
                    }
                    (Ok(Applied::Placed), _) => {
                        parents.remove(id);
                    }
                    _ => {}
                }
            }
            if applied.as_ref().is_ok_and(|a| *a != Applied::Meta) {
                record_origin(&to, m, &from);
            }
            match applied {
                Ok(Applied::Meta) => {
                    let meta = docs.get(&rel);
                    let text = |k: &str| meta.and_then(|v| v[k].as_str()).filter(|s| !s.is_empty()).map(str::to_string);
                    entry.name = text("name").unwrap_or(entry.name);
                    entry.version = text("version").unwrap_or_default();
                }
                Ok(Applied::Merged) => entry.merged.push(name),
                Ok(Applied::Extends) => entry.extends.push(name),
                Ok(Applied::Placed) if existed => entry.overrides.push(name),
                Ok(Applied::Placed) => entry.added.push(name),
                Err(e) => entry.skipped.push((name, e)),
            }
        }
        report.mods.push(entry);
    }
    inherit_class_tables(&mut out, root, &parents, keep);
    retexture_models(&mut out, root, &models, &images, &owners, &mut report);
    // Ships the mods bring get the UI art their model implies, unless they ship their own (shipart.rs).
    let mut ids: Vec<String> =
        mods.iter().flat_map(|m| std::fs::read_dir(m.join("ships")).into_iter().flatten().flatten()).filter_map(|e| e.file_name().into_string().ok()).collect();
    ids.sort();
    ids.dedup();
    crate::shipart::generate(&mut out, root, &ids);
    if keep.is_none() && !copied {
        let placed: Vec<PathBuf> = out.placed.iter().filter_map(|p| p.strip_prefix(root).ok()).map(Path::to_path_buf).collect();
        if let Err(e) = std::fs::write(root.join(OVERLAY_STATE), state_text(&canonical_base, &stamp, &placed)) {
            eprintln!("warning: mod overlay: cannot write {}: {e}", OVERLAY_STATE);
        }
    }
    Ok(report)
}

/// Why a mod entry that is a link is skipped.
pub(crate) const LINK_SKIPPED: &str = "a link; mod files must be plain files";

/// A model file the engine loads textures for: the overlay's `ships/` and `models/` GLBs.
fn is_model(rel: &Path) -> bool {
    rel.extension().is_some_and(|e| e == "glb") && (rel.starts_with("ships") || rel.starts_with("models"))
}

/// The retail texture key a mod file `textures/<name>.png` stands for (any case of name and extension, `.tga` optional); `None` for any
/// other path, `textures/surface/...` (baked surface maps) included.
fn texture_override(rel: &Path) -> Option<String> {
    let mut parts = rel.components();
    let (dir, file) = (parts.next()?, parts.next()?);
    let file = Path::new(file.as_os_str());
    if parts.next().is_some() || dir.as_os_str() != "textures" || !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        return None;
    }
    Some(crate::retail_tex::key(&file.file_stem()?.to_string_lossy()))
}

/// Not retail: writes, in place of the link, a copy of each model in `models` that uses a texture in `textures`, with that texture
/// replaced (retail_tex.rs). A model that uses none stays a link, and finding that out reads only its JSON chunk. A texture no model
/// uses is reported on the mod whose file won.
fn retexture_models(
    out: &mut Writer,
    root: &Path,
    models: &BTreeSet<PathBuf>,
    images: &HashMap<String, Vec<u8>>,
    owners: &HashMap<String, (usize, String)>,
    report: &mut ModReport,
) {
    if images.is_empty() {
        return;
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    for rel in models {
        let path = root.join(rel);
        if !crate::retail_tex::uses_any(&path, images) {
            continue;
        }
        let Some((bytes, keys)) = std::fs::read(&path).ok().and_then(|b| crate::retail_tex::retexture(&b, images)) else { continue };
        if let Err(e) = out.write(&path, &bytes) {
            eprintln!("mod textures: cannot write {}: {e}", rel.display());
        }
        used.extend(keys);
    }
    let mut unused: Vec<_> = owners.iter().filter(|(k, _)| !used.contains(*k)).map(|(_, (i, name))| (*i, name.clone())).collect();
    unused.sort();
    for (i, name) in unused {
        report.mods[i].unused_textures.push(name);
    }
}

/// How a mod file combines with what the layers below it left at its path (docs/modding.md "What a mod can change").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeRule {
    /// `mod.json`: read for the mod's details, never placed.
    Meta,
    /// One of [`MERGED`]: objects combine key by key, arrays and scalars replace.
    Merged,
    /// A `.json` file with `"extends"`: merged over its parent ([`extends_parent`]), then `set` pointers; `extends` and `set` dropped.
    Extends,
    /// `textures/<retail texture name>.png`: swapped into every model that uses that texture, not placed as a file.
    Texture,
    /// Anything else: the file replaces the one below it whole.
    Replaced,
}

/// The rule for the mod file `rel` (relative to the mod folder, `/` separators). `doc` is the file's JSON when it is a `.json` file
/// (whether it holds `"extends"` decides between [`MergeRule::Extends`] and [`MergeRule::Replaced`]); `None` reads as no `extends`.
/// The same decision the overlay makes when it lays the file down.
pub fn merge_rule(rel: &str, doc: Option<&Value>) -> MergeRule {
    if rel == "mod.json" {
        MergeRule::Meta
    } else if MERGED.contains(&rel) {
        MergeRule::Merged
    } else if rel.ends_with(".json") && doc.is_some_and(|v| v.get("extends").is_some()) {
        MergeRule::Extends
    } else if texture_override(Path::new(rel)).is_some() {
        MergeRule::Texture
    } else {
        MergeRule::Replaced
    }
}

/// Puts the files of one mod that extend another (the tail of `mf`) after the files of the same mod they extend, so a chain
/// (`a` extends `b`, which extends `c`) is merged from its end; otherwise sorted names. A file extending itself (`layout` extends
/// `layout`) extends the layer below. A circle is broken where it is first met; `--check-mod` reports it.
fn extends_order(mf: &mut [PathBuf], docs: &HashMap<PathBuf, Value>) {
    let first = mf.iter().position(|r| docs.get(r).is_some_and(|v| v.get("extends").is_some())).unwrap_or(mf.len());
    let tail: Vec<PathBuf> = mf[first..].to_vec();
    let slash = |r: &PathBuf| r.to_string_lossy().replace('\\', "/");
    let parent = |r: &PathBuf| -> Option<usize> {
        let to = extends_parent(&slash(r), docs.get(r)?["extends"].as_str()?)?;
        tail.iter().position(|o| slash(o) == to && o != r)
    };
    // 0 unseen, 1 in progress (a circle), 2 placed.
    fn visit(i: usize, parent: &dyn Fn(&PathBuf) -> Option<usize>, tail: &[PathBuf], state: &mut [u8], out: &mut Vec<PathBuf>) {
        if state[i] != 0 {
            return;
        }
        state[i] = 1;
        if let Some(p) = parent(&tail[i]) {
            visit(p, parent, tail, state, out);
        }
        state[i] = 2;
        out.push(tail[i].clone());
    }
    let (mut state, mut out) = (vec![0u8; tail.len()], Vec::with_capacity(tail.len()));
    for i in 0..tail.len() {
        visit(i, &parent, &tail, &mut state, &mut out);
    }
    mf[first..].clone_from_slice(&out);
}

/// The file (relative to the asset root, `/` separators) that `rel` with `"extends": parent` is laid over: for `ships/<id>/<file>`
/// and `maps/<id>/<file>` the same file of ship or map `parent`, for any other file the sibling `<parent>.json`. `None` when `rel` has
/// no file name or `parent` is not a name (a path: `../x`, `/x`).
pub fn extends_parent(rel: &str, parent: &str) -> Option<String> {
    if !is_name(parent) {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        [top @ ("ships" | "maps"), _, file] => Some(format!("{top}/{parent}/{file}")),
        [dirs @ .., file] if !file.is_empty() => Some(dirs.iter().map(|d| format!("{d}/")).collect::<String>() + &format!("{parent}.json")),
        _ => None,
    }
}

/// What the mod's JSON file `name` (`/` separators; `doc`, its parsed content) becomes when laid over the overlay `root` built so far
/// (the base and the layers below it): a [`MERGED`] file merged into `root`'s (a missing or non-object one starts empty), a file with
/// `extends` laid over its parent in `root` ([`extends_parent`], [`extend`]). `None`: neither, the file is placed as it is. An `Err`
/// is why the overlay skips the file (the layer below's stays). The overlay's own step (`apply_file`), and `authoring::resolve_doc`'s.
pub(crate) fn lay_json(root: &Path, name: &str, doc: Option<&Value>, warnings: &mut Vec<String>) -> Result<Option<(Value, Applied)>, String> {
    if MERGED.contains(&name) {
        // The file earlier layers left in the overlay; a missing one starts empty, an unreadable one is an error.
        let to = root.join(name);
        let mut b = if to.exists() { crate::data::load_as::<Value>(&to, None).map_err(|e| e.to_string())? } else { Value::Null };
        if !b.is_object() {
            b = Value::Object(Default::default())
        }
        merge(&mut b, doc.unwrap_or(&Value::Null));
        return Ok(Some((b, Applied::Merged)));
    }
    let Some(v) = doc.filter(|v| name.ends_with(".json") && v.get("extends").is_some()) else { return Ok(None) };
    let parent = v["extends"].as_str().unwrap_or_default();
    if !is_name(parent) {
        return Err(format!("extends takes the name of a ship, a map or a file beside this one, not a path: {}", v["extends"]));
    }
    let parent_path = extends_parent(name, parent).map(|rel| root.join(rel)).ok_or_else(|| format!("cannot place the file extended by '{parent}'"))?;
    if !parent_path.exists() {
        return Err(format!("extends unknown '{parent}' (no {})", parent_path.display()));
    }
    let b = crate::data::load_as::<Value>(&parent_path, None).map_err(|e| format!("extends '{parent}': {e}"))?;
    let (b, found) = extend(b, v, name, Some(root))?;
    warnings.extend(found);
    Ok(Some((b, Applied::Extends)))
}

/// Puts one mod file into the overlay at `to`. An `Err` leaves the base file in place; the caller logs it and goes on.
/// `doc`: the file's parsed JSON, for a `.json` file. `warnings`: what went wrong without stopping the file (a keyed removal of an
/// entry the list has not).
fn apply_file(out: &mut Writer, name: &str, from: &Path, to: &Path, base: &Path, doc: Option<&Value>, warnings: &mut Vec<String>) -> Result<Applied, String> {
    fn io(what: &'static str) -> impl Fn(std::io::Error) -> String {
        move |e| format!("{what}: {e}")
    }
    let json = |v: &Value| serde_json::to_vec(v).map_err(|e| format!("cannot write the merged file: {e}"));
    if name == "mod.json" {
        return Ok(Applied::Meta);
    }
    if MERGED.contains(&name) || (name.ends_with(".json") && doc.is_some_and(|v| v.get("extends").is_some())) {
        // The overlay's root is `to` minus `name`.
        let root = name.split('/').try_fold(to, |p, _| p.parent()).ok_or("cannot place the file")?;
        if let Some((b, applied)) = lay_json(root, name, doc, warnings)? {
            out.write(to, &json(&b)?).map_err(io("cannot write the merged file"))?;
            return Ok(applied);
        }
    }
    // A model that names retail textures (`retail:<name>`) gets them from the player's import (retail_tex.rs).
    let model = name.ends_with(".glb") && (name.starts_with("ships/") || name.starts_with("models/"));
    match model.then(|| std::fs::read(from).ok().and_then(|bytes| crate::retail_tex::bake(&bytes, base))).flatten() {
        Some(baked) => out.write(to, &baked).map_err(io("cannot write the baked model"))?,
        None => out.link(from, to).map_err(io("cannot place the file"))?,
    }
    Ok(Applied::Placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_rule_and_extends_parent_name_the_overlays_own_decisions() {
        let ext = serde_json::json!({"extends": "P"});
        assert_eq!(merge_rule("mod.json", None), MergeRule::Meta);
        assert_eq!(merge_rule("data/weapons/guns.json", Some(&ext)), MergeRule::Merged, "a merged path merges even with extends");
        assert_eq!(merge_rule("ships/S/ship.json", Some(&ext)), MergeRule::Extends);
        assert_eq!(merge_rule("ships/S/ship.json", Some(&serde_json::json!({"points": 1}))), MergeRule::Replaced);
        assert_eq!(merge_rule("ships/S/ship.json", None), MergeRule::Replaced);
        assert_eq!(merge_rule("textures/Hull_Planks.PNG", None), MergeRule::Texture);
        assert_eq!(merge_rule("textures/surface/x.png", None), MergeRule::Replaced);
        assert_eq!(merge_rule("ships/S/model.glb", None), MergeRule::Replaced);
        for m in MERGED {
            assert_eq!(merge_rule(m, None), MergeRule::Merged, "{m}");
        }
        assert_eq!(extends_parent("ships/New/ship.json", "Ship_Old").as_deref(), Some("ships/Ship_Old/ship.json"));
        assert_eq!(extends_parent("maps/m2/map.json", "m1").as_deref(), Some("maps/m1/map.json"));
        assert_eq!(extends_parent("fx/Red_Engine.json", "Engine").as_deref(), Some("fx/Engine.json"));
        assert_eq!(extends_parent("data/render/look.json", "base").as_deref(), Some("data/render/base.json"));
        assert_eq!(extends_parent("top.json", "other").as_deref(), Some("other.json"));
        assert_eq!(extends_parent("ships/S/sub/x.json", "y").as_deref(), Some("ships/S/sub/y.json"), "only depth 3 is by id");
    }

    #[test]
    fn mod_json_new_keys_default_and_read_leniently() {
        let none: ModJson = serde_json::from_str("{}").unwrap();
        assert_eq!((none.format, none.game_version, none.requires), (None, None, None));
        let all: ModJson = serde_json::from_str(r#"{"$schema": "x", "format": 1, "game_version": "0.2.0", "requires": ["a", "b"], "future": 1}"#).unwrap();
        assert_eq!((all.format, all.game_version.as_deref(), all.requires), (Some(1), Some("0.2.0"), Some(vec!["a".into(), "b".into()])));
        let wrong: ModJson = serde_json::from_str(r#"{"format": "one", "game_version": 2, "requires": "a", "name": 5}"#).unwrap();
        assert_eq!((wrong.format, wrong.game_version, wrong.requires, wrong.name), (None, None, None, None), "wrong types count as absent");
        let dir = std::env::temp_dir().join(format!("procyon-modjson-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (f, meta) in [("plain", "{}"), ("new", r#"{"format": 2, "game_version": "9.0.0", "requires": ["plain", "ghost"]}"#)] {
            std::fs::create_dir_all(dir.join("mods").join(f)).unwrap();
            std::fs::write(dir.join("mods").join(f).join("mod.json"), meta).unwrap();
        }
        let list = installed_in(&dir, None);
        let by = |id: &str| list.iter().find(|m| m.id == id).unwrap().clone();
        assert_eq!((by("plain").format, by("plain").game_version.as_str(), by("plain").requires.len()), (1, "", 0));
        assert_eq!((by("new").format, by("new").game_version.as_str(), by("new").requires.clone()), (2, "9.0.0", vec!["plain".to_string(), "ghost".to_string()]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mod_arguments_must_name_folders() {
        let dir = std::env::temp_dir().join(format!("procyon-modargs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("m")).unwrap();
        std::fs::write(dir.join("f.json"), "{}").unwrap();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (m, f, gone) = (dir.join("m").to_string_lossy().into_owned(), dir.join("f.json").to_string_lossy().into_owned(), dir.join("gone").to_string_lossy().into_owned());
        assert_eq!(mod_args(&args(&["game", "--map", "x"])).unwrap(), Vec::<PathBuf>::new());
        assert_eq!(mod_args(&args(&["game", "--mod", &m, "--mod", &m])).unwrap(), vec![dir.join("m"), dir.join("m")]);
        let error = mod_args(&args(&["game", "--mod", &m, "--mod", &gone])).unwrap_err();
        assert!(error.contains(&gone) && error.contains("no such folder"), "{error}");
        let error = mod_args(&args(&["game", "--mod", &f])).unwrap_err();
        assert!(error.contains(&f) && error.contains("file"), "{error}");
        assert!(mod_args(&args(&["game", "--mod"])).unwrap_err().contains("takes"));
        assert!(mod_args(&args(&["game", "--mod", "--map", "x"])).unwrap_err().contains("takes"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("0.2.0"), Some([0, 2, 0]));
        assert_eq!(parse_version("v1.10"), Some([1, 10, 0]));
        assert_eq!(parse_version("0.3.1-beta+x"), Some([0, 3, 1]));
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("soon"), None);
        assert!(parse_version("0.10.0") > parse_version("0.9.9"), "not as text");
    }

    #[test]
    fn warnings_name_the_mod_for_a_newer_engine_requirement_and_missing_or_disabled_requirements() {
        let mod_ = |id: &str, enabled: bool, game_version: &str, requires: &[&str]| Installed {
            id: id.into(),
            enabled,
            format: 1,
            game_version: game_version.into(),
            requires: requires.iter().map(|s| s.to_string()).collect(),
            ..Installed::default()
        };
        let all = [
            mod_("base", true, "", &[]),
            mod_("off", false, "", &[]),
            mod_("fancy", true, "0.10.0", &["base", "off", "ghost"]),
            mod_("old", true, "0.2.0", &[]),
            mod_("odd", true, "x", &[]),
        ];
        assert!(all[0].warnings(&all, "0.2.0").is_empty());
        let w = all[2].warnings(&all, "0.9.0");
        assert_eq!(w.len(), 3, "{w:?}");
        assert!(w[0].contains("\"fancy\"") && w[0].contains("0.10.0") && w[0].contains("0.9.0"), "{w:?}");
        assert!(w[1].contains("\"off\"") && w[1].contains("switched off"), "{w:?}");
        assert!(w[2].contains("\"ghost\"") && w[2].contains("not installed"), "{w:?}");
        assert!(all[3].warnings(&all, "0.2.0").is_empty(), "the same version is enough");
        assert_eq!(all[4].warnings(&all, "0.2.0").len(), 1, "an unreadable version is reported, not fatal");
        let newer = Installed { format: MOD_FORMAT + 1, ..mod_("f", true, "", &[]) };
        assert!(newer.warnings(&[], "0.2.0")[0].contains("format"));
    }

    #[test]
    fn the_merged_list_in_docs_modding_md_is_this_one() {
        let doc = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/modding.md")).unwrap();
        let row = doc.lines().find(|l| l.contains("**merged**, deep")).expect("the merge rule row of docs/modding.md");
        let mut listed: Vec<&str> = row.split('|').nth(1).unwrap().split('`').skip(1).step_by(2).collect();
        let mut code: Vec<&str> = MERGED.to_vec();
        listed.sort();
        code.sort();
        assert_eq!(listed, code, "docs/modding.md and modding::MERGED list different files");
    }

    #[test]
    fn only_an_empty_or_marked_folder_may_be_rebuilt_as_an_overlay() {
        let dir = std::env::temp_dir().join(format!("procyon_overlay_guard_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(disposable(&dir), "a missing folder");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(disposable(&dir), "an empty folder");
        std::fs::write(dir.join(OVERLAY_LOCK), "").unwrap();
        assert!(disposable(&dir), "only the lock of a build that stopped at once");
        std::fs::write(dir.join("notes.txt"), "mine").unwrap();
        assert!(!disposable(&dir), "somebody's files are never deleted");
        std::fs::write(dir.join(OVERLAY_MARK), "").unwrap();
        assert!(disposable(&dir), "an overlay the game built");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Every file under `root` (the overlay's own bookkeeping files left out) with its bytes.
    fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut files = vec![];
        walk(root, Path::new(""), &mut files);
        let own = |r: &PathBuf| r == Path::new(OVERLAY_MARK) || r == Path::new(OVERLAY_STATE) || r == Path::new(OVERLAY_LOCK) || r == Path::new("sentinel");
        files.into_iter().filter(|r| !own(r)).map(|r| (r.to_string_lossy().replace('\\', "/"), std::fs::read(root.join(&r)).unwrap())).collect()
    }

    /// The folders under `root`, to see that no empty one is left behind.
    fn folders(root: &Path) -> BTreeSet<PathBuf> {
        fn go(d: &Path, out: &mut BTreeSet<PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_type().unwrap().is_dir()) {
                out.insert(e.path());
                go(&e.path(), out);
            }
        }
        let mut out = BTreeSet::new();
        go(root, &mut out);
        out.into_iter().map(|p| p.strip_prefix(root).unwrap().to_path_buf()).collect()
    }

    /// An overlay built again over the same base keeps its base links and redoes only the mods' files, and comes out exactly as a fresh
    /// build: a file the mod no longer has goes (with the folder it made), an override is undone, a merge starts again from the base.
    /// A changed base, or a partial overlay, is built whole again.
    #[test]
    fn an_overlay_built_again_over_the_same_base_is_reused_and_equals_a_fresh_build() {
        let dir = std::env::temp_dir().join(format!("procyon-overlay-reuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, m, out, fresh) = (dir.join("assets"), dir.join("mod"), dir.join("out"), dir.join("fresh"));
        for d in ["ships/Ship_A", "data"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::fs::write(base.join("ships/Ship_A/ship.json"), r#"{"hp": 10, "speed": 5}"#).unwrap();
        std::fs::write(base.join("data/kept.json"), r#"{"k": 1}"#).unwrap();
        std::fs::write(base.join("data/replaced.json"), r#"{"r": 1}"#).unwrap();
        let write = |rel: &str, text: &str| {
            std::fs::create_dir_all(m.join(rel).parent().unwrap()).unwrap();
            std::fs::write(m.join(rel), text).unwrap();
        };
        write("ships/Ship_New/ship.json", r#"{"extends": "Ship_A", "hp": 99}"#);
        write("data/replaced.json", r#"{"r": 2}"#);
        write("ships/Ship_A/ship.json", r#"{"extends": "Ship_A", "speed": 7}"#);
        let same_as_fresh = |why: &str| {
            let _ = std::fs::remove_dir_all(&fresh);
            let want = overlay_into(&base, std::slice::from_ref(&m), &fresh).unwrap();
            let got = overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
            assert_eq!(tree(&out), tree(&fresh), "{why}");
            assert_eq!(folders(&out), folders(&fresh), "{why}: no folder is left behind");
            assert_eq!(format!("{:?}", got.mods[0].overrides), format!("{:?}", want.mods[0].overrides), "{why}: the report too");
            assert_eq!(format!("{:?}", got.mods[0].added), format!("{:?}", want.mods[0].added), "{why}: the report too");
        };
        overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
        assert!(out.join(OVERLAY_STATE).is_file());
        // A file no build makes: it outlives a reuse, not a rebuild.
        std::fs::write(out.join("sentinel"), "").unwrap();
        std::fs::remove_file(m.join("ships/Ship_New/ship.json")).unwrap();
        std::fs::remove_dir(m.join("ships/Ship_New")).unwrap();
        std::fs::remove_file(m.join("data/replaced.json")).unwrap();
        write("ships/Ship_A/ship.json", r#"{"extends": "Ship_A", "hp": 3}"#);
        write("data/added.json", r#"{"a": 1}"#);
        same_as_fresh("the mod changed");
        assert!(out.join("sentinel").exists(), "the overlay was reused, not rebuilt");
        assert!(!out.join("ships/Ship_New").exists(), "the mod's new ship is gone with its folder");
        assert_eq!(std::fs::read_to_string(out.join("data/replaced.json")).unwrap(), r#"{"r": 1}"#, "the override is undone");
        let ship: Value = serde_json::from_slice(&std::fs::read(out.join("ships/Ship_A/ship.json")).unwrap()).unwrap();
        assert_eq!((ship["hp"].as_i64(), ship["speed"].as_i64()), (Some(3), Some(5)), "the extend starts from the base again");
        assert_eq!(std::fs::read_to_string(base.join("ships/Ship_A/ship.json")).unwrap(), r#"{"hp": 10, "speed": 5}"#, "the base is untouched");
        // The base changes (imported again): a new stamp, so the overlay is built whole and has the base's new file.
        std::fs::write(base.join("data/new_in_base.json"), "{}").unwrap();
        same_as_fresh("the base changed");
        assert!(!out.join("sentinel").exists(), "a changed base rebuilds the overlay");
        assert!(out.join("data/new_in_base.json").exists());
        // A partial overlay leaves no state: the next whole build does not reuse it.
        std::fs::write(out.join("sentinel"), "").unwrap();
        overlay_some_into(&base, std::slice::from_ref(&m), &out, &|r| r.starts_with("ships")).unwrap();
        assert!(!out.join(OVERLAY_STATE).exists() && !out.join("data/kept.json").exists());
        same_as_fresh("after a partial overlay");
        assert!(out.join("data/kept.json").exists());
        // A build that stopped half way left no state, so it is not reused either.
        std::fs::write(out.join("sentinel"), "").unwrap();
        std::fs::remove_file(out.join(OVERLAY_STATE)).unwrap();
        same_as_fresh("after a build that did not finish");
        assert!(!out.join("sentinel").exists());
        // A state file that names a path out of the overlay is not followed: nothing outside is removed, the overlay is built whole.
        std::fs::write(dir.join("outside.json"), "{}").unwrap();
        let state = std::fs::read_to_string(out.join(OVERLAY_STATE)).unwrap();
        std::fs::write(out.join(OVERLAY_STATE), format!("{state}../outside.json\n")).unwrap();
        std::fs::write(out.join("sentinel"), "").unwrap();
        same_as_fresh("after a state file that names a path outside");
        assert!(dir.join("outside.json").exists() && !out.join("sentinel").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A base and a mod with one file each (`data/base.json`, `data/added.json`) under a new scratch folder.
    fn small_overlay(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("procyon-overlay-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/base.json"), "{}").unwrap();
        std::fs::write(m.join("data/added.json"), r#"{"a": 1}"#).unwrap();
        (dir, base, m)
    }

    /// A mod file of the last build that cannot be undone (here a folder stands where it was; on Windows, a file another program
    /// holds) is not forgotten: the overlay is built whole, so nothing the mod no longer has is left in it.
    #[test]
    fn a_mod_file_that_cannot_be_undone_rebuilds_the_overlay_whole() {
        let (dir, base, m) = small_overlay("undo-fails");
        let out = dir.join("out");
        overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
        std::fs::remove_file(out.join("data/added.json")).unwrap();
        std::fs::create_dir_all(out.join("data/added.json/held")).unwrap();
        std::fs::write(out.join("data/added.json/held/x"), "").unwrap();
        std::fs::remove_file(m.join("data/added.json")).unwrap();
        overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
        assert!(!out.join("data/added.json").exists(), "what the mod no longer has is gone");
        assert!(out.join("data/base.json").is_file() && out.join(OVERLAY_STATE).is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Builds of one overlay by two processes do not overlap (#136: a state file of one would forget the other's files): a build waits
    /// while another process holds `<overlay>.lock`. A second handle on the lock file stands in for the other process.
    #[test]
    fn a_build_waits_while_another_process_holds_the_overlay_lock() {
        let (dir, base, m) = small_overlay("lock");
        let out = dir.join("out");
        let held = lock_overlay(&out).expect("the lock file can be made");
        assert!(out.join(OVERLAY_LOCK).is_file(), "the lock is in the overlay, nothing is written beside it");
        let build = std::thread::spawn({
            let (base, m, out) = (base.clone(), m.clone(), out.clone());
            move || overlay_into(&base, std::slice::from_ref(&m), &out).unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!out.join(OVERLAY_STATE).exists() && !build.is_finished(), "the build waits for the lock");
        drop(held);
        build.join().unwrap();
        assert!(out.join(OVERLAY_STATE).is_file() && out.join("data/added.json").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A base file that is a symlink is stamped by the file it points to: the overlay links that file (resolved), so a changed target
    /// is a changed base and the overlay is not reused.
    #[cfg(unix)]
    #[test]
    fn the_stamp_follows_a_symlinked_base_file() {
        let (dir, base, _) = small_overlay("symlink-stamp");
        std::fs::write(dir.join("target.json"), "{}").unwrap();
        std::os::unix::fs::symlink(dir.join("target.json"), base.join("data/linked.json")).unwrap();
        let before = base_listing(&base).1;
        std::fs::write(dir.join("target.json"), r#"{"changed": true}"#).unwrap();
        assert_ne!(base_listing(&base).1, before, "the symlink is unchanged, its target is not");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// #136: several game instances start at once and build the same shared `local/overlay`; none may panic. Threads stand in for the
    /// instances: they hammer one link (the "File exists" panic of the issue) and build the whole overlay over each other.
    #[cfg(unix)]
    #[test]
    fn concurrent_builds_of_one_shared_overlay_do_not_panic() {
        let dir = std::env::temp_dir().join(format!("procyon-overlay-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data"), dir.join("shared")] {
            std::fs::create_dir_all(d).unwrap();
        }
        for i in 0..40 {
            std::fs::write(base.join(format!("data/f{i}.json")), "{}").unwrap();
        }
        std::fs::write(m.join("data/extra.json"), "{}").unwrap();
        let (source, target) = (base.join("data/f0.json"), dir.join("shared/f0.json"));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (base, m, source, target) = (base.clone(), m.clone(), source.clone(), target.clone());
                std::thread::spawn(move || {
                    let mut out = Writer::new(target.parent().unwrap()).unwrap();
                    for _ in 0..200 {
                        out.link(&source, &target).unwrap();
                    }
                    for _ in 0..3 {
                        overlay_report(&base, std::slice::from_ref(&m), None);
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("an overlay build panicked");
        }
        assert_eq!(std::fs::read_link(&target).unwrap(), std::fs::canonicalize(source).unwrap());
        assert!(dir.join("local/overlay/data/extra.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn extends_sees_a_sibling_mod_file_whatever_the_directory_order() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-test-{}", std::process::id()));
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/a.json"), r#"{"x": 1, "y": 1}"#).unwrap();
        std::fs::write(m.join("data/a.json"), r#"{"x": 2}"#).unwrap();
        std::fs::write(m.join("data/b.json"), r#"{"extends": "a", "y": 3}"#).unwrap();
        let root = overlay(&base, &[m], None);
        let b: Value = read(&root.join("data/b.json")).unwrap();
        assert_eq!((b["x"].as_i64(), b["y"].as_i64()), (Some(2), Some(3)), "b extends the mod's own a.json, not the base one");
        // overlay files may be links to the base: replacing one must never write through to the original
        assert_eq!(std::fs::read_to_string(base.join("data/a.json")).unwrap(), r#"{"x": 1, "y": 1}"#);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_chain_of_extends_inside_one_mod_is_merged_from_its_end() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-chain-{}", std::process::id()));
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        // Sorted by name, `a` (extends `b`) would come before `b` (extends `c`), and `a` would find no `b` yet.
        std::fs::write(m.join("data/c.json"), r#"{"x": 1}"#).unwrap();
        std::fs::write(m.join("data/b.json"), r#"{"extends": "c", "y": 2}"#).unwrap();
        std::fs::write(m.join("data/a.json"), r#"{"extends": "b", "z": 3}"#).unwrap();
        let root = overlay(&base, &[m], None);
        let a: Value = read(&root.join("data/a.json")).unwrap();
        assert_eq!((a["x"].as_i64(), a["y"].as_i64(), a["z"].as_i64()), (Some(1), Some(2), Some(3)));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn only_mod_drops_the_installed_mods() {
        let inst = |id: &str, enabled: bool| Installed { id: id.into(), enabled, dir: PathBuf::from(id), ..Installed::default() };
        let list = || vec![inst("a", true), inst("b", false), inst("c", true)];
        let folder = || vec![PathBuf::from("x"), PathBuf::from("y")];
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (shown, dirs) = pick_mods(&args(&["game", "--mod", "x"]), list(), folder()).unwrap();
        assert_eq!(dirs, [PathBuf::from("a"), "c".into(), "x".into(), "y".into()], "default: switched-on installed mods, then --mod");
        assert_eq!(shown.len(), 3);
        let (shown, dirs) = pick_mods(&args(&["game", "--only-mod", "--mod", "x"]), list(), folder()).unwrap();
        assert_eq!(dirs, [PathBuf::from("x"), "y".into()], "--only-mod: the --mod folders alone, in order");
        assert!(shown.is_empty(), "installed mods are not offered to `requires` either");
        assert!(pick_mods(&args(&["game", "--only-mod"]), list(), vec![]).unwrap_err().contains("--mod"));
        assert_eq!(pick_mods(&args(&["game"]), list(), vec![]).unwrap().1.len(), 2, "no flag, no --mod: the installed mods as before");
        assert!(pick_mods(&args(&["--only-mod"]), list(), folder()).unwrap().1.len() == 4, "argv[0] is the program, not a flag");
    }

    #[test]
    fn discovery_lists_folders_and_keeps_enabled_order() {
        let dir = std::env::temp_dir().join(format!("procyon-mods-list-{}", std::process::id()));
        for (f, meta) in [("a", r#"{"name": "Alpha", "version": "1"}"#), ("b", r#"{"id": "bee"}"#), ("c", "")] {
            std::fs::create_dir_all(dir.join("mods").join(f)).unwrap();
            if !meta.is_empty() {
                std::fs::write(dir.join("mods").join(f).join("mod.json"), meta).unwrap();
            }
        }
        std::fs::write(dir.join("mods.json"), r#"{"enabled": ["c", "bee", "gone"]}"#).unwrap();
        let bundled = dir.join("bundled");
        std::fs::create_dir_all(bundled.join("a")).unwrap();
        std::fs::create_dir_all(bundled.join("zz")).unwrap();
        std::fs::write(bundled.join("a/mod.json"), r#"{"name": "Shadowed"}"#).unwrap();
        let mut list = installed_in(&dir, Some(&bundled));
        let ids: Vec<_> = list.iter().map(|m| (m.id.as_str(), m.enabled)).collect();
        assert_eq!(ids, [("c", true), ("bee", true), ("a", false), ("zz", false)], "enabled first in file order, unknown ids ignored, bundled listed too");
        assert_eq!(list[2].name, "Alpha", "the user folder wins over a bundled mod of the same id");
        list[2].enabled = true;
        save_enabled_in(&dir, &list);
        assert_eq!(installed_in(&dir, Some(&bundled)).iter().filter(|m| m.enabled).count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn default_bundled_mods_start_on_until_switched_off() {
        let dir = std::env::temp_dir().join(format!("procyon-mods-default-{}", std::process::id()));
        let bundled = dir.join("bundled");
        for (root, f) in [(&bundled, "speed"), (&bundled, "plain"), (&dir.join("mods"), "mine")] {
            std::fs::create_dir_all(root.join(f)).unwrap();
            std::fs::write(root.join(f).join("mod.json"), if f == "plain" { "{}" } else { r#"{"default": true}"# }).unwrap();
        }
        let on = |list: &[Installed]| list.iter().filter(|m| m.enabled).map(|m| m.id.clone()).collect::<Vec<_>>();
        let mut list = installed_in(&dir, Some(&bundled));
        assert_eq!(on(&list), ["speed"], "no mods.json yet: only the bundled default is on; a user folder cannot switch itself on");
        let i = list.iter().position(|m| m.id == "speed").unwrap();
        list[i].enabled = false;
        save_enabled_in(&dir, &list);
        assert!(on(&installed_in(&dir, Some(&bundled))).is_empty(), "switching a default mod off is remembered");
        std::fs::write(dir.join("mods.json"), r#"{"enabled": ["plain"]}"#).unwrap();
        assert_eq!(on(&installed_in(&dir, Some(&bundled))), ["plain", "speed"], "an older mods.json without `disabled` keeps the default on");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn collision_shapes_merge_by_type() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-collision-{}", std::process::id()));
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/collision.json"), r#"{"Island01": {"min": [0, 0, 0], "max": [1, 1, 1]}}"#).unwrap();
        std::fs::write(m.join("data/collision.json"), r#"{"Island_Ours": {"min": [0, 0, 0], "max": [2, 2, 2]}}"#).unwrap();
        let c: Value = read(&overlay(&base, &[m], None).join("data/collision.json")).unwrap();
        assert!(c["Island01"].is_object() && c["Island_Ours"].is_object(), "a mod's scenery type is added beside the retail ones");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn dock_points_merge_by_type() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-docks-{}", std::process::id()));
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/docks.json"), r#"{"Base_X": {"points": [{"label": "DockPoint1", "pos": [0, 0, 0], "yaw": 0}], "tender": true}}"#).unwrap();
        std::fs::write(m.join("data/docks.json"), r#"{"FerrumTown": {"points": [{"label": "Berth1", "pos": [1, 2, 0], "yaw": 1.5}], "tender": true}}"#).unwrap();
        let c: Value = read(&overlay(&base, &[m], None).join("data/docks.json")).unwrap();
        assert!(c["Base_X"]["points"].is_array() && c["FerrumTown"]["points"].is_array(), "a mod's dock points are added beside the retail ones");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// A mod's `data/boarding.json` adds types beside the retail ones and changes only what it gives of a type it names.
    #[test]
    fn boarding_points_merge_by_type() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-boarding-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/boarding.json"), r#"{"Base_X": {"points": [[0, 0, 0]]}, "Ship_Y": {"points": [[1, 0, 0]], "crew": [1, 1, 1, 1, 1, 1, 1, 0]}}"#).unwrap();
        std::fs::write(m.join("data/boarding.json"), r#"{"Base_New": {"points": [[5, 5, 0]]}, "Ship_Y": {"points": [[2, 0, 0], [3, 0, 0]]}}"#).unwrap();
        let c: Value = read(&overlay(&base, &[m], None).join("data/boarding.json")).unwrap();
        assert_eq!(c["Base_X"]["points"], serde_json::json!([[0, 0, 0]]), "a retail type the mod leaves alone stays");
        assert_eq!(c["Base_New"]["points"], serde_json::json!([[5, 5, 0]]), "a new type is added");
        assert_eq!(c["Ship_Y"]["points"].as_array().unwrap().len(), 2, "the points the mod gives replace the type's");
        assert_eq!(c["Ship_Y"]["crew"][0], 1, "the type's crew it does not give stays");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn crew_nodes_merge_by_scenery_type_across_mods() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-crew-nodes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, a, b) = (dir.join("assets"), dir.join("a"), dir.join("b"));
        for (d, text) in [
            (&base, r#"{"Town": [{"name": "Crew_Walk_A_0", "pos": [0, 0, 0]}]}"#),
            (&a, r#"{"Pier": [{"name": "Crew_Work_0", "pos": [1, 0, 0]}]}"#),
            (&b, r#"{"Town": [{"name": "Crew_Walk_B_0", "pos": [2, 0, 0]}]}"#),
        ] {
            std::fs::create_dir_all(d.join("data")).unwrap();
            std::fs::write(d.join("data/crew_nodes.json"), text).unwrap();
        }
        let c: Value = read(&overlay(&base, &[a, b], None).join("data/crew_nodes.json")).unwrap();
        assert!(c["Pier"].is_array(), "the first mod's type is added");
        assert_eq!(c["Town"][0]["name"], "Crew_Walk_B_0", "a type a later mod gives replaces its list (arrays replace)");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_ship_extending_a_retail_hull_with_crew_nodes_keeps_the_hulls_other_keys() {
        let (dir, root) = bad_mod(
            "crew-nodes-extends",
            &[("ships/Ship_X/ship.json", r#"{"race": "Navy", "core_hp": 80, "guns": {"G": {"arc_deg": 90, "gun": "Y"}}}"#)],
            &[("ships/Ship_Crewed/ship.json", r#"{"extends": "Ship_X", "crew_nodes": [{"name": "Crew_Walk_P_0", "pos": [0, 1, 2]}]}"#)],
        );
        let s: Value = read(&root.join("ships/Ship_Crewed/ship.json")).unwrap();
        assert_eq!((s["race"].as_str(), s["core_hp"].as_i64(), s["guns"]["G"]["gun"].as_str()), (Some("Navy"), Some(80), Some("Y")));
        assert_eq!(s["crew_nodes"][0]["name"], "Crew_Walk_P_0");
        assert!(s.get("extends").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn set_replaces_one_value_inside_an_array() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-set-{}", std::process::id()));
        let (base, m) = (dir.join("assets"), dir.join("mod"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/a.json"), r#"{"list": [{"fx": "x", "pos": 1}, {"fx": "y"}]}"#).unwrap();
        std::fs::write(m.join("data/a.json"), r#"{"extends": "a", "set": {"/list/1/fx": "z"}}"#).unwrap();
        let root = overlay(&base, &[m], None);
        let a: Value = read(&root.join("data/a.json")).unwrap();
        assert_eq!(a, serde_json::json!({"list": [{"fx": "x", "pos": 1}, {"fx": "z"}]}));
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// #927: the kind a class inherits through `extends` is what resolving the chain gives: a `null` key is no key (the loader reads
    /// it so), and `unset` drops an inherited kind key, so the class reads its own id.
    #[test]
    fn an_inherited_kind_fills_a_null_key_and_yields_to_unset() {
        use crate::scenario::ClassKind;
        let parent = serde_json::json!({"race": "Navy"});
        let file = "ships/Rock_Gun/ship.json";
        let (null, _) = extend(parent.clone(), &serde_json::json!({"extends": "Asteroid_Big_Armed", "kind": null}), file, None).unwrap();
        assert_eq!(null["kind"], "asteroid", "{null}");
        assert_eq!(ClassKind::of("Rock_Gun", &null), ClassKind::by_name("Asteroid_Big_Armed"));
        let (unset, _) = extend(parent, &serde_json::json!({"extends": "Asteroid_Big_Armed", "unset": ["/kind"]}), file, None).unwrap();
        assert!(unset.get("kind").is_none() && unset["armed"] == true, "{unset}");
    }
    #[test]
    fn unset_removes_an_inherited_key_and_only_a_list_of_pointers_is_the_feature() {
        let (dir, root) = bad_mod(
            "unset",
            &[("ships/Ship_X/ship.json", r#"{"race": "Navy", "tow": {"tower": [0, 1, 0]}, "guns": {"G": {"gun": "Y"}, "H": {"gun": "Z"}}, "a/b": 1}"#)],
            &[
                ("ships/Ship_Y/ship.json", r#"{"extends": "Ship_X", "core_hp": 5, "unset": ["/tow", "/guns/H", "/a~1b", "/nope", "/race/0"]}"#),
                ("ships/Ship_Z/ship.json", r#"{"extends": "Ship_X", "unset": "data"}"#),
            ],
        );
        let y: Value = read(&root.join("ships/Ship_Y/ship.json")).unwrap();
        assert_eq!(y, serde_json::json!({"race": "Navy", "guns": {"G": {"gun": "Y"}}, "core_hp": 5}));
        let z: Value = read(&root.join("ships/Ship_Z/ship.json")).unwrap();
        assert_eq!(z["unset"], "data", "not a list of pointers: plain data, as before");
        // the warnings name each pointer with nothing to remove; the file still loads
        let parent: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("assets/ships/Ship_X/ship.json")).unwrap()).unwrap();
        let diff = serde_json::json!({"extends": "Ship_X", "unset": ["/tow", "/nope", "/race/0", "", "x"], "set": {"/tow/tower": [1, 1, 1]}});
        let (out, warnings) = extend(parent, &diff, "ships/Ship_Y/ship.json", None).unwrap();
        assert!(out.get("tow").is_none() && out.get("unset").is_none(), "set first, then unset: {out}");
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        assert!(warnings[0].contains("'/nope'"), "{warnings:?}");
        // RFC 6901: `/a/` names the key "" of `a`
        let (out, warnings) = extend(serde_json::json!({"a": {"": 1, "b": 2}}), &serde_json::json!({"extends": "x", "unset": ["/a/"]}), "x.json", None).unwrap();
        assert!(out == serde_json::json!({"a": {"b": 2}}) && warnings.is_empty(), "{out} {warnings:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    /// A synthetic base + one mod in a temp dir; `files` are the mod's (path, text). Returns the overlay root and the stderr-free state.
    fn bad_mod(tag: &str, base_files: &[(&str, &str)], files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("procyon-mod-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (root, list) in [("assets", base_files), ("mod", files)] {
            for (f, text) in list {
                let p = dir.join(root).join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, text).unwrap();
            }
        }
        let root = overlay(&dir.join("assets"), &[dir.join("mod")], None);
        (dir, root)
    }
    #[test]
    fn bad_json_in_a_merged_file_is_skipped_and_the_base_file_survives() {
        let (dir, root) = bad_mod(
            "bad-merged",
            &[("data/collision.json", r#"{"Island01": 1}"#), ("data/a.json", r#"{"x": 1}"#)],
            &[("data/collision.json", "Island_Ours: not json"), ("data/a.json", r#"{"x": 2}"#)],
        );
        let c: Value = read(&root.join("data/collision.json")).unwrap();
        assert_eq!(c, serde_json::json!({"Island01": 1}), "neither an empty value nor a half merge");
        assert_eq!(read(&root.join("data/a.json")).unwrap()["x"], 2, "the mod's other files still load");
        let e = crate::data::load_as::<Value>(&dir.join("mod/data/collision.json"), Some("mod")).unwrap_err().to_string();
        assert!(e.contains("collision.json") && e.contains("mod \"mod\"") && e.contains("line 1 column"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn bad_json_in_mod_json_does_not_stop_the_mod_or_panic() {
        let (dir, root) = bad_mod("bad-modjson", &[("data/a.json", r#"{"x": 1}"#)], &[("mod.json", "not json"), ("data/a.json", r#"{"x": 2}"#)]);
        assert_eq!(read(&root.join("data/a.json")).unwrap()["x"], 2);
        assert!(!root.join("mod.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn bad_json_in_an_extends_file_and_a_bad_extends_leave_the_base_file() {
        let (dir, root) = bad_mod(
            "bad-extends",
            &[("data/a.json", r#"{"x": 1}"#), ("data/c.json", r#"{"x": 1}"#), ("data/d.json", r#"{"list": [1]}"#)],
            &[
                ("data/a.json", "extends a, not json"),
                ("data/b.json", r#"{"extends": "missing", "y": 1}"#),
                ("data/c.json", r#"{"extends": "c", "y": 3}"#),
                ("data/d.json", r#"{"extends": "d", "set": {"/list/5": 1}}"#),
            ],
        );
        assert_eq!(read(&root.join("data/a.json")).unwrap(), serde_json::json!({"x": 1}), "unparsable extends file: base stays");
        assert!(!root.join("data/b.json").exists(), "unknown parent: nothing added");
        assert_eq!(read(&root.join("data/c.json")).unwrap(), serde_json::json!({"x": 1, "y": 3}), "a good extends file in the same mod still applies");
        assert_eq!(read(&root.join("data/d.json")).unwrap(), serde_json::json!({"list": [1]}), "a set path that does not exist leaves the base");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn merge_overrides_nested_keys_only() {
        let mut b = serde_json::json!({"physics": {"MaxSpeed": 10.0, "Mass": 5}, "name": "a"});
        merge(&mut b, &serde_json::json!({"physics": {"MaxSpeed": 20.0}}));
        assert_eq!(b["physics"]["MaxSpeed"], 20.0);
        assert_eq!(b["physics"]["Mass"], 5);
    }
    /// Temp dir with a base and a mod from (path, text) lists; returns (dir, report).
    fn report_for(tag: &str, base_files: &[(&str, &str)], files: &[(&str, &str)]) -> (PathBuf, ModReport) {
        let dir = std::env::temp_dir().join(format!("procyon-mod-report-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (root, list) in [("assets", base_files), ("mod", files)] {
            for (f, text) in list {
                let p = dir.join(root).join(f);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, text).unwrap();
            }
        }
        let (_, report) = overlay_report(&dir.join("assets"), &[dir.join("mod")], None);
        (dir, report)
    }
    #[test]
    fn report_sorts_files_into_override_merge_extends_added_and_skipped() {
        let (dir, r) = report_for(
            "all",
            &[("data/a.json", r#"{"x": 1}"#), ("data/collision.json", "{}"), ("data/base.json", r#"{"y": 1}"#)],
            &[
                ("mod.json", r#"{"name": "Demo", "version": "2.1"}"#),
                ("data/a.json", r#"{"x": 2}"#),
                ("data/collision.json", r#"{"K": 1}"#),
                ("data/child.json", r#"{"extends": "base", "y": 2}"#),
                ("data/new.json", "{}"),
                ("data/broken.json", "not json"),
            ],
        );
        let m = &r.mods[0];
        assert_eq!((m.name.as_str(), m.version.as_str()), ("Demo", "2.1"));
        assert_eq!(m.overrides, ["data/a.json"]);
        assert_eq!(m.merged, ["data/collision.json"]);
        assert_eq!(m.extends, ["data/child.json"]);
        assert_eq!(m.added, ["data/new.json"]);
        assert_eq!(m.skipped.len(), 1);
        assert!(m.skipped[0].0 == "data/broken.json" && m.skipped[0].1.contains("line 1 column"), "{:?}", m.skipped);
        let text = r.lines().join("\n");
        assert!(text.contains("Demo 2.1") && text.contains("overrides 1: data/a.json") && text.contains("skipped 1:"), "{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn report_skips_a_bad_extends_with_the_loader_error() {
        let (dir, r) = report_for("badext", &[], &[("data/c.json", r#"{"extends": "nope"}"#)]);
        assert!(r.mods[0].skipped[0].1.contains("extends unknown 'nope'"), "{:?}", r.mods[0].skipped);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn report_caps_long_lists_and_names_the_rest() {
        let files: Vec<(String, String)> = (0..20).map(|i| (format!("data/f{i:02}.json"), "{}".into())).collect();
        let base: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), t.as_str())).collect();
        let (dir, r) = report_for("cap", &base, &base);
        assert_eq!(r.mods[0].overrides.len(), 20);
        let lines = r.lines();
        assert!(lines.len() < 8, "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("overrides 20:") && l.contains("+12 more")), "{lines:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn report_for_no_mods_is_one_short_line() {
        let (root, r) = overlay_report(Path::new("nowhere"), &[], None);
        assert_eq!(root, Path::new("nowhere"));
        assert_eq!(r.lines(), ["mods: none (vanilla)"]);
        // a clean layer of the game's own is dropped from the report; one that skipped something stays
        let own = PathBuf::from("content");
        let clean = ModReport { mods: vec![ModEntry { dir: own.clone(), ..Default::default() }] };
        assert!(clean.without(&own).mods.is_empty());
        let bad = ModReport { mods: vec![ModEntry { dir: own.clone(), skipped: vec![("a".into(), "b".into())], ..Default::default() }] };
        assert_eq!(bad.without(&own).mods.len(), 1);
    }
    /// A tiny GLB with one material named `name` and `image` as its texture.
    fn model_with_texture(name: &str, image: &[u8]) -> Vec<u8> {
        let doc = serde_json::json!({"asset": {"version": "2.0"}, "buffers": [{"byteLength": image.len()}], "bufferViews": [{"buffer": 0, "byteLength": image.len()}],
            "images": [{"bufferView": 0, "mimeType": "image/png"}], "textures": [{"source": 0}],
            "materials": [{"name": name, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]});
        crate::data::derive::tests::glb(doc, image)
    }
    fn has(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }
    #[test]
    fn a_mods_texture_png_replaces_that_retail_texture_in_every_model_that_uses_it() {
        let dir = std::env::temp_dir().join(format!("procyon-mod-textures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, a, b) = (dir.join("assets"), dir.join("a"), dir.join("b"));
        let old = crate::shipart::png(2, 2, &[7u8; 16]);
        let (first, second) = (crate::shipart::png(4, 4, &[1u8; 64]), crate::shipart::png(8, 8, &[2u8; 256]));
        let put = |p: PathBuf, bytes: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        };
        put(base.join("ships/Ship_A/model.glb"), &model_with_texture("Hull_Planks.tga", &old));
        put(base.join("ships/Ship_B/model.glb"), &model_with_texture("Other.tga", &old));
        put(base.join("models/scenery/Pier.glb"), &model_with_texture("hull_planks.tga", &old));
        // a mod model asks for the retail texture, which the import has
        put(
            a.join("ships/Ship_Mine/model.glb"),
            &crate::data::derive::tests::glb(
                serde_json::json!({"asset": {"version": "2.0"}, "buffers": [{"byteLength": 4}], "materials": [{"name": "retail:hull_planks"}]}),
                &[0; 4],
            ),
        );
        put(a.join("textures/HULL_PLANKS.PNG"), &first);
        put(a.join("textures/typo_name.png"), &first);
        put(b.join("textures/Hull_Planks.tga.png"), &second);
        put(b.join("textures/surface/Other.png"), &first);
        let (root, report) = overlay_report(&base, &[a, b], Some(dir.join("overlay")));
        for rel in ["ships/Ship_A/model.glb", "models/scenery/Pier.glb", "ships/Ship_Mine/model.glb"] {
            let out = std::fs::read(root.join(rel)).unwrap();
            assert!(has(&out, &second) && !has(&out, &first), "{rel}: the later mod's picture, and only it");
            assert!(!std::fs::symlink_metadata(root.join(rel)).unwrap().file_type().is_symlink(), "{rel} is a rewritten copy");
        }
        #[cfg(unix)]
        assert!(std::fs::symlink_metadata(root.join("ships/Ship_B/model.glb")).unwrap().file_type().is_symlink(), "a model using no overridden texture stays a link");
        assert!(!root.join("textures/Hull_Planks.tga.png").exists() && !root.join("textures/HULL_PLANKS.PNG").exists(), "texture files are not placed");
        assert!(root.join("textures/surface/Other.png").exists(), "textures/surface/ keeps its own meaning");
        assert_eq!(report.mods[0].textures, ["textures/HULL_PLANKS.PNG", "textures/typo_name.png"]);
        assert_eq!(report.mods[0].unused_textures, ["textures/typo_name.png"], "a name no model uses is a warning on its mod");
        assert!(report.mods[1].unused_textures.is_empty() && report.mods[1].textures.len() == 1);
        let text = report.lines().join("\n");
        assert!(text.contains("texture overrides 2") && text.contains("warning: no model uses 1") && text.contains("typo_name.png"), "{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_texture_file_that_is_not_a_png_is_skipped_with_a_reason() {
        let (dir, report) = report_for("badpng", &[], &[("textures/x.png", "not a picture")]);
        assert_eq!(report.mods[0].skipped[0].0, "textures/x.png");
        assert!(report.mods[0].textures.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Makes `link` point at `target`; false where this system will not let a test make links (Windows without the privilege).
    fn try_link(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link);
        // A folder junction needs no privilege, unlike a symlink.
        #[cfg(windows)]
        let made = if target.is_dir() {
            std::os::windows::fs::symlink_dir(target, link).or_else(|_| {
                let ok = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(target).output()?.status.success();
                if ok { Ok(()) } else { Err(io::Error::other("mklink /J failed")) }
            })
        } else {
            std::os::windows::fs::symlink_file(target, link)
        };
        made.map_err(|e| eprintln!("skipped: cannot make a link here: {e}")).is_ok()
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procyon-mod-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// #863 and mod files that are links: a link in a mod (to a folder, to a file, or to nothing) is skipped with a reason, never
    /// followed, and the rest of the mod loads; a later mod's file under the linked name stays inside the overlay.
    #[test]
    fn links_in_a_mod_are_skipped_and_nothing_outside_the_overlay_changes() {
        let dir = scratch("links");
        let (base, first, second, outside, out) = (dir.join("assets"), dir.join("first"), dir.join("second"), dir.join("outside"), dir.join("out"));
        for d in [base.join("data"), first.join("data"), first.join("sounds"), second.join("zz"), outside.clone()] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(outside.join("victim.txt"), "mine").unwrap();
        std::fs::write(base.join("data/a.json"), r#"{"x": 1}"#).unwrap();
        std::fs::write(first.join("data/a.json"), r#"{"x": 2}"#).unwrap();
        std::fs::write(second.join("zz/victim.txt"), "theirs").unwrap();
        if !try_link(&outside, &first.join("zz")) {
            return std::fs::remove_dir_all(dir).unwrap();
        }
        // A link to nothing and a link to a file outside (not where links to files need a privilege).
        let files = try_link(&dir.join("gone.ogg"), &first.join("sounds/x.ogg")) && try_link(&outside.join("victim.txt"), &first.join("data/b.json"));
        let report = overlay_into(&base, &[first, second], &out).unwrap();
        let skipped: Vec<(&str, &str)> = report.mods[0].skipped.iter().map(|(f, why)| (f.as_str(), why.as_str())).collect();
        let links: &[&str] = if files { &["zz", "sounds/x.ogg", "data/b.json"] } else { &["zz"] };
        for f in links {
            assert!(skipped.contains(&(*f, LINK_SKIPPED)), "{f}: {skipped:?}");
        }
        assert_eq!(read(&out.join("data/a.json")).unwrap()["x"], 2, "the mod's other files load");
        assert!(!out.join("data/b.json").exists() && !out.join("sounds/x.ogg").exists());
        assert_eq!(std::fs::read_to_string(outside.join("victim.txt")).unwrap(), "mine", "nothing is written outside the overlay");
        assert_eq!(std::fs::read_to_string(out.join("zz/victim.txt")).unwrap(), "theirs", "the later mod's file is an ordinary overlay file");
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The overlay replaces what is at a path, a link included, and never writes through it or into a folder outside the overlay.
    #[test]
    fn the_overlay_writer_never_writes_through_a_link_or_outside_the_overlay() {
        let dir = scratch("writer");
        let (root, outside) = (dir.join("overlay"), dir.join("outside"));
        for d in [&root, &outside] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(outside.join("base.json"), "base").unwrap();
        let mut w = Writer::new(&root).unwrap();
        assert!(w.write(&root.join("../escape.txt"), b"x").is_err(), "a path that leaves the overlay");
        assert!(!dir.join("escape.txt").exists());
        if !try_link(&outside, &root.join("out")) {
            return std::fs::remove_dir_all(dir).unwrap();
        }
        if try_link(&outside.join("base.json"), &root.join("f.json")) {
            w.write(&root.join("f.json"), b"merged").unwrap();
            assert_eq!(std::fs::read_to_string(root.join("f.json")).unwrap(), "merged");
            assert_eq!(std::fs::read_to_string(outside.join("base.json")).unwrap(), "base", "the link was replaced, not written through");
        }
        assert!(w.write(&root.join("out/x.json"), b"x").is_err());
        assert!(w.link(&outside.join("base.json"), &root.join("out/sub/y.json")).is_err());
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1, "nothing made outside");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn extends_takes_a_name_not_a_path() {
        for bad in ["../x", "/x", "a/b", "..", "C:x", "a\\b", ""] {
            assert_eq!(extends_parent("top.json", bad), None, "{bad}");
            assert_eq!(extends_parent("ships/S/ship.json", bad), None, "{bad}");
        }
        assert_eq!(extends_parent("fx/Mine.json", "Damaged Section_Heavy").as_deref(), Some("fx/Damaged Section_Heavy.json"), "retail effect names have spaces");
        let dir = scratch("extends-path");
        let (base, m, out) = (dir.join("assets"), dir.join("mod"), dir.join("out"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(dir.join("secret.json"), r#"{"s": 1}"#).unwrap();
        std::fs::write(m.join("data/up.json"), r#"{"extends": "../../secret"}"#).unwrap();
        std::fs::write(m.join("top.json"), format!("{{\"extends\": {:?}}}", dir.join("secret").display().to_string())).unwrap();
        let report = overlay_into(&base, &[m], &out).unwrap();
        let skipped = &report.mods[0].skipped;
        assert_eq!(skipped.len(), 2, "{skipped:?}");
        assert!(skipped.iter().all(|(_, why)| why.contains("not a path")), "{skipped:?}");
        assert!(!out.join("data/up.json").exists() && !out.join("top.json").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// An editor or a check that builds overlays over and over leaves no origins behind once it forgets the folder.
    #[test]
    fn a_forgotten_overlay_leaves_no_origins() {
        let dir = scratch("origins");
        let (base, m, out) = (dir.join("assets"), dir.join("mod"), dir.join("out"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/a.json"), r#"{"x": 1}"#).unwrap();
        std::fs::write(m.join("data/b.json"), r#"{"extends": "a", "y": 2}"#).unwrap();
        overlay_into(&base, &[m], &out).unwrap();
        assert!(origin_of(&out.join("data/b.json")).is_some());
        forget_overlay(&out);
        assert!(origin_of(&out.join("data/b.json")).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
