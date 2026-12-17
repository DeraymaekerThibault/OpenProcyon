//! The surface for tools built on this crate, such as the mission and mod editor. Everything here is a thin, documented wrapper over
//! the code the game itself runs (no second implementation), and none of it starts a window, reads a command line or touches the
//! game's own folders: a tool should call these instead of reaching into `lib.rs`, `modding` or `rules` internals, which may change.
//!
//! - [`base_assets`]: where the imported assets are, with no side effects.
//! - [`ENGINE_VERSION`]: the version of this engine, for "made with" stamps and compatibility checks.
//! - [`overlay_into`]: the merged asset tree of a base plus mods, built into a folder the tool chooses. The game's shared
//!   `local/overlay` is never used, so several tools and game instances can run side by side (#136).
//! - [`read_merged`] / [`read_map`]: a JSON file of such a root (or of the base folder), read like the game reads it; an error names
//!   the file and the mod that provided it.
//! - [`read_resolved`] / [`resolve_doc`]: a file as the game loads it, entry-level `extends` of the weapon tables resolved too, read
//!   from such a root or made from a document a tool holds unsaved.
//! - [`ship_classes`]: the ship class ids a root offers (what a mission ship's `type` may name); [`mission_files`]: the files of a map
//!   folder that are its mission's rather than its map's.
//! - [`rule_schema`]: the mission rule vocabulary as JSON, the same document `--dump-rule-schema` writes.
//! - [`RuleReport`]: the file `--rule-report <file>` writes (what each rule of a mission did in one play), to parse.
//! - [`sound_duration`]: how long a sound file (Ogg Vorbis) plays, read with the decoder the game plays it with.
//! - [`schemas`]: JSON Schemas of `ship.json`, `guns.json`, `bullets.json`, `data/crew_nodes.json`, `data/lights.json`, `mod.json`, `maps/<id>/map.json`, `mission.json`, `script.json` and `media.json` of a map, `data/collision.json` and `data/docks.json` (`--dump-schemas <dir>`).
//! - [`check_mission`]: the mission checker behind `--check-mission`, on JSON values in memory.
//! - [`check_mission_in`] with [`MissionLookups`]: `--check-mission` itself on documents in memory: the rules and the ship classes,
//!   sounds and pictures they name, looked up in an asset tree as the game looks them up.
//! - [`defined_names`] / [`accepted_names`]: the names a mission defines per kind of rule field, and exactly the names a field of
//!   that kind accepts (derived from the checker's own test, so a `group` field also offers players and placed ships' groups).
//! - [`visit_fields`] / [`visit_fields_mut`] / [`split_group`]: every rule field that names something (group, volume, point, point set,
//!   speech event, rule ...) with its kind and JSON pointer, read or for rewriting; the walk the checker itself runs.
//! - [`Finding`]: what the checkers find, located by `path` (printed) and `pointer` (a JSON pointer); [`unknown_key_findings`] gives
//!   the unknown-key warnings of any document with the nearest known key.
//! - [`merge_rule`] / [`extends_parent`] / [`MERGED`]: how a mod file combines with the overlay below it, and what an `extends` file
//!   is laid over.
//! - [`keyed_lists`] / [`extend`] / [`merge_keyed`]: which lists of a map or mission file merge by key (and by which field), and the
//!   whole `extends` merge (keyed lists, `merge`, `$remove`, `set`, `unset`) a mod file gets over its parent.
//! - [`scenery_transform`] / [`game_rotation`]: a map object's `pos` / `rot` as the world transform the map spawner places it at.
//! - [`Formation`] / [`formation_slots`]: the fleet formations and their slot offsets in the leader's frame.
//! - [`game_to_bevy`] / [`bevy_to_game`] / [`mount_rotation`]: the files' axes and `rot` triples as the loader reads them.
//! - [`resolved_ship`]: a ship as the loader sees it ([`ResolvedShip`]): speed, thrust, mass, hit points, mounts and every hardpoint
//!   in game axes, each value with its [`Source`] (a JSON pointer into `ship.json`, a model node, or a fallback rule), serializable.
//!   It is built from the merged document the loader hands back, so which of `ship.json` and the model wins is decided once.
//! - [`scenery_collision`]: the `data/collision.json` entry of a scenery type made from its model (`--scenery-collision`), so a mod's
//!   own island or rock blocks ships and shells.
//! - [`class_models`] / [`ClassModels`]: the model a ship class is drawn with (its own, or a base's scenery model) and the one its
//!   points are derived from, for a `ship.json` value that may be unsaved.
//! - [`class_kind`] / [`ClassKind`]: what a map object of a ship class is (scenery kind, takes an owner, armed): the class's own
//!   `ship.json` keys, else the class it `extends`, else its name (PROVISIONAL), for a `ship.json` value that may be unsaved.
//! - [`class_role`] / [`ClassRole`]: whether a ship class is a ship or the class of a base, island, asteroid or wreck (its
//!   [`class_kind`], then whether the loader draws it with a scenery model); [`class_geometry`]: the hit layers (its
//!   `geometry.json`, or its model's) and model hardpoints the loader builds a class from, as [`Facts`] (the shape
//!   [`read_model`] reads from a model: [`Layer`]s and [`Point`]s).
//! - [`effective_banks`] / [`panel_banks`]: each gun mount's bank as the loader gives it (stated, or the weapon-panel slot it derives),
//!   and the banks the weapon panel shows with their mounts, for a `ship.json` value that may be unsaved; nothing is drawn.
//! - [`templates`] / [`expand_template`]: the mission templates of `content/templates/` (dialogue, cutscene, failsafe,
//!   reach a point, ambush on arrival, escort, sink a group) and their expansion into plain rules and tasks.
//! - [`crew_kind`] / [`CREW_KINDS`]: crew node names.
//! - [`SceneryKind`]: what a scenery type is (see [`class_kind`]); [`scenery_types`]: every scenery
//!   type and scenery class of a folder with what the engine has for it; [`is_armed`]: whether a type is armed, from its class's
//!   `ship.json` value; [`class_tables`]: the per-class tables, whose entries a class inherits through `extends`.
//! - [`weapon_users_among`] / [`WeaponUse`] / [`BULLET_KEYS`]: every place that names a gun or bullet (mounts, guns firing it, a
//!   mission's `arms_pool`, mines, dragons, `OP Place Mines`, entries extending it, `data/ai/weapons.json`): what deleting or renaming
//!   it breaks.
//! - [`gun_mount`] / [`GunMount`] / [`is_fixed_mount`]: a gun's mount class and whether the Arms screen can swap it.
//! - [`lobby_check_folder`] / [`lobby_check`] / [`LobbyCheck`]: whether a map is a campaign map, whether the skirmish lobby lists it
//!   (its folder's `mission.json` counts), its rows, and why it cannot start.
//! - [`Race`]: the fleet types, their `race` numbers in a map (`Race::from_twt` / `twt`) and the ship `race` names
//!   (`Race::class_name` / `from_class`); `Race::PLAYABLE` are the fleet races.
//! - [`shown_ship_name`]: the name the menus show for a ship class; [`RETAIL_STRING_PREFIX`] / [`mod_string_id`]: string ids for a
//!   mod's own texts that no retail id has.
//! - [`swap_candidates`]: the guns the Arms screen offers in place of a stock gun.
//! - [`skies`] / [`map_sky`] / [`scene_models`]: the skies and models a map can name, and the sky a map's `sky` draws;
//!   [`scenery_models`]: the models that can become a new scenery type of their own name.
//! - [`next_dock_label`] / [`dock_number`]: a new dock point's label and the number a label gives; [`game_rot`]: the inverse of
//!   [`game_rotation`], a rotation as the nine numbers of `rot`.
//! - [`ref_ids`]: the ids a field marked `x-ref` may name in a root, for a picker.
//! - [`is_retail_mission`] / [`MOD_FOLDERS`] / [`bundled_mods_dir_for`]: the retail mission ids, the top folders of a mod, and the
//!   bundled mods folder of a game binary.
//! - Items of other modules that the editor needs, re-exported so it can import them from here: [`MOD_FORMAT`] /
//!   [`parse_version`] / [`Installed`] / [`installed`] / [`installed_in`] / [`ONLY_MOD`] (`modding`), [`Equivalence`] (the
//!   comparison choice of the rule language), [`user_dir`] / [`human_ship`] (`campaign`), [`DEFAULT_SHIP`], [`Imported`] /
//!   [`imported`] (whether a folder holds an import of this engine's version).
//!
//! Errors: what a user should read comes as a [`Finding`], one type for every call here. A call that can fail returns
//! `Result<_, Finding>` (level [`Level::Error`], `file` the file of the tree it is about, empty when none); a checker returns every
//! [`Finding`] it has; a list read from several files ([`scenery_types`], [`ref_ids`]) returns what reads and a [`Finding`] for each
//! file that is there but does not read (a missing file is no error). A `Finding` converts into its message (`String::from`), so a
//! tool's `?` in a function returning `Result<_, String>` keeps working; printed with `{}` it reads `ERROR: <message>`. What only code reads (a missing optional file: `None`) stays
//! as it is.
//!
//! Shared code: no UI and no view imports.

// A `Finding` is large, and every `Result` here carries one: the error path reads files and is no hot path.
#![allow(clippy::result_large_err)]

use std::path::{Path, PathBuf};

use serde_json::Value;

mod annotate;
mod banks;
mod check_mod;
mod classes;
mod collision;
mod json;
#[cfg(test)]
mod keyed_tests;
mod lists;
mod rule_report;
mod scenery_types;
mod sound;
mod templates;
mod weapon_users;
/// Whether a model's mesh layer is a damage variant (`<A>Damage_<B>`, swapped in when the section `<A>_<B>` is destroyed) rather than
/// part of the intact hull: true when the name contains `Damage_`. The one rule the game, `--check-mod` and the ship art use, so a tool
/// listing a model's sections must skip these layers too.
pub use crate::data::derive::is_damage_layer;
pub use crate::data::resolved::{Hardpoint, HardpointKind, ResolvedMount, ResolvedSection, ResolvedShip, Source, Sourced};
pub use annotate::REF_KINDS;
pub use banks::{GunBank, effective_banks, panel_banks};
pub use check_mod::{CHECK_MOD_VERSION, check_mod, check_mod_in, unknown_key_findings, unknown_keys};
pub use classes::{ClassRole, class_geometry, class_kind, class_role};
pub use collision::scenery_collision;
pub use json::to_json_string;
pub use lists::{dock_number, game_rot, map_sky, next_dock_label, ref_ids, scene_models, scenery_models, skies, swap_candidates};
pub use rule_report::{RULE_REPORT_VERSION, RuleReport, RuleReportEntry, RuleReportOutcome};
pub use sound::sound_duration;
pub use templates::{Expansion, Parameter, Template, expand_template, templates};

/// The keys of a gun entry that name a bullet, as the loader reads them.
pub use crate::data::BULLET_KEYS;
pub use crate::data::{GunMount, gun_mount, is_fixed_mount};
pub use crate::menu::{LobbyCheck, lobby_check, lobby_check_folder, shown_ship_name};
pub use crate::scenario::{ClassKind, Race, SceneryKind};
pub use scenery_types::{SceneryType, is_armed, scenery_types};
pub use weapon_users::{WeaponTable, WeaponUse, WeaponUseKind, weapon_users_among};

/// The prefix every retail string id of `menu/strings.json` has. A mod's file is merged into the retail table key by key, so an id
/// of the mod's own must not start with it (docs/modding.md "Strings and names"); [`mod_string_id`] makes one that does not.
pub const RETAIL_STRING_PREFIX: &str = "IDGS_";

/// A string id for a text of the mod `mod_id` (`menu/strings.json`, a ship's `display_name`): `MOD_<MOD ID>_<KEY>`, upper-case, every
/// character that is not an ASCII letter or digit read as `_`. No retail id has it ([`RETAIL_STRING_PREFIX`]), and the mod's id keeps
/// two mods' ids apart.
pub fn mod_string_id(mod_id: &str, key: &str) -> String {
    let part = |t: &str| t.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect::<String>();
    format!("MOD_{}_{}", part(mod_id), part(key))
}
pub use crate::modding::{MERGED, MergeRule, ModEntry, ModReport, extends_parent, merge_rule};
pub use crate::rules::check::{FieldVisit, Finding, JsonPath, Level, Segment, accepted_names, defined_names, split_group};

/// The one error a user reads, from every call here that can fail: a [`Finding`] of level [`Level::Error`] about `file` (a path
/// inside the asset tree, `/` separators; empty when the error is not about one file of it), with no place inside the file. Its
/// `message` is the whole text, file name included where the cause names one.
pub(crate) fn failure(file: &str, message: impl Into<String>) -> Finding {
    Finding::in_file(Level::Error, file, JsonPath::default(), message)
}

/// The text a call of this module gave as its error before it returned a [`Finding`]: the finding's `message`. Kept so that a
/// tool's `?` in a function returning `Result<_, String>` still compiles; prefer handling the [`Finding`].
impl From<Finding> for String {
    fn from(f: Finding) -> String {
        f.message
    }
}
/// [`check_mission`] plus what `--check-mission` looks up (ship classes, sounds, the backdrop picture) in an asset tree, for documents
/// held in memory: the same findings as `--check-mission` gives for the saved files.
pub use crate::rules::cli::{MissionLookups, check_mission_in};

/// Calls `f` for every string field of a mission's rules that names something, as the checker reads them: each condition and action of
/// `rules`, the nested conditions of `OP Any Of` / `OP Not`, and the `complete_when` / `fail_when` lists of `tasks`. A [`FieldVisit`]
/// gives the JSON `pointer` of the field in `mission` (a `/rules/3/actions/0/Group`), its `kind()` as the rule schema names it
/// (`group`, `player`, `path`, `volume`, `task`, `point`, `timer`, `flag`, `counter`, `campaign_counter`, `rule`, `speech_event`,
/// `point_set`, `map_text`, `message`, `team`, `ship_name`, and the plain `bool`, `number`, `enum`, `text`), the field's name, the
/// `item_type()` of the condition or action, its `role()` and the `text`. Entries of a Type the schema does not know are skipped, as the
/// checker skips them. A `group` field's text is `Group` or `Group,Unit` ([`split_group`]); a `rule` field is matched by its trimmed
/// text. It is the very walk behind `--check-mission`, [`defined_names`] and the unused-definition warnings, so a rename that follows it
/// changes what the checker reads. Only rules and tasks are walked, not the definitions (`volumes`, `groups`, ...): renaming those is
/// the caller's edit.
pub fn visit_fields(mission: &Value, f: &mut dyn FnMut(&FieldVisit)) {
    crate::rules::check::visit_located(mission, f);
}

/// [`visit_fields`] for a rename: `f` gets each field and a copy of its text, and a change it makes to the copy is written back into
/// `mission` at the field's pointer after the walk (so `f` never sees its own edits). Same fields, same order.
pub fn visit_fields_mut(mission: &mut Value, f: &mut dyn FnMut(&FieldVisit, &mut String)) {
    crate::rules::check::visit_located_mut(mission, f);
}

/// The models a ship class is drawn with and derives from ([`class_models`]), paths relative to the root with `/` separators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassModels {
    /// The model the class is drawn with: its own `ships/<model or id>/model.glb`, or, when that file is missing, the scenery model
    /// its `scene` names (`<scene>.glb` anywhere under `models/`). When neither exists this is still the own path, which is missing.
    pub drawn: String,
    /// The model its section layers and hardpoints (the points) are derived from: `drawn` for a class with no `geometry` and no
    /// `ships/<id>/geometry.json` of its own (a mod's new base), else its own `model.glb`.
    pub points: String,
}

/// The models of the ship class `id` of `root` whose `ship.json` is `ship` (a merged document, or the file as a tool holds it, saved or
/// not, `extends` and all: resolved as [`class_kind`] does, so a class with no model of its own gets its parent's; then only its
/// `model`, `geometry` and `scene` are read), decided as the loader and `--check-mod` decide them (`data::ship_models`); see
/// [`ClassModels`]. Files are looked up in `root`.
pub fn class_models(root: &Path, id: &str, ship: &Value) -> ClassModels {
    let ship = &classes::merged_class(root, id, ship);
    let (drawn, points) = crate::data::ship_models(root, id, ship["model"].as_str(), ship["geometry"].as_str(), ship["scene"].as_str());
    ClassModels { drawn, points }
}

/// The version of this engine (the crate version).
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the converted (base) assets are: `PROCYON_ASSETS`, else the checkout's `assets/`, else the per-user folder the importer
/// fills; the same lookup the game uses. `None` when that folder does not exist (nothing imported). Builds no overlay and writes
/// nothing, unlike `assets_dir()`.
pub fn base_assets() -> Option<PathBuf> {
    crate::find_base_assets().filter(|dir| dir.is_dir())
}

/// Builds the asset tree of `base` with `mods` laid over it (in order, later ones win; the same merge the game applies to `--mod`
/// folders) into `out`, and says what each mod did. `out` is replaced whole, so it must be missing, empty or an overlay this function
/// built earlier; any other folder is an error and is left alone. Nothing outside `out` is written. With no mods nothing is built:
/// use `base` itself as the root. The error (a [`Finding`] about no file of the tree) says why nothing was built.
pub fn overlay_into(base: &Path, mods: &[PathBuf], out: &Path) -> Result<ModReport, Finding> {
    crate::modding::overlay_into(base, mods, out).map_err(|e| failure("", e))
}

/// Reads the JSON file `rel` (`data/weapons/guns.json`, `ships/<id>/ship.json`, with `/` separators) of `root`: a folder
/// [`overlay_into`] built, or the base assets themselves. The game's shared overlay is never touched (unlike `data::map_json`, which
/// goes through `assets_dir()`). The error is a [`Finding`] about `rel` whose message is the loader's: the file, the mod that provided
/// it (its own file, not the overlay copy) and serde's line and column; a missing file is an error too (`root.join(rel).is_file()`
/// tells it apart). A `rel` that leaves `root` (absolute or with `..`) is refused, as a finding about no file.
pub fn read_merged(root: &Path, rel: &str) -> Result<Value, Finding> {
    if Path::new(rel).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err(failure("", format!("{rel}: the path must stay inside the asset folder")));
    }
    crate::data::load_as(&root.join(rel), None).map_err(|e| failure(rel, e.to_string()))
}

/// [`read_merged`] of a file that may be missing: `None` when there is no file `rel`, an error when it is there but does not read.
pub(crate) fn read_present(root: &Path, rel: &str) -> Result<Option<Value>, Finding> {
    if root.join(rel).is_file() { read_merged(root, rel).map(Some) } else { Ok(None) }
}

/// The JSON file `rel` (`/` separators) of `root` as the game loads it: [`read_merged`], then, for the files whose entries may `extends` another entry
/// of the same file (`guns.json` and `bullets.json` of `data/weapons/`; the loader's own list, `data::ENTRY_EXTENDS`), `$schema`
/// dropped and every entry's `extends` resolved (`data::extend_entries`). The one call for "what the game reads", so a caller never has to
/// know which files have entry-level `extends`. An entry that cannot be resolved (an unknown parent, a circle) is left as written
/// and is no error here, though the game refuses to load the table: the value then shows a table the game will not load. To know,
/// run [`check_mod`] (`--check-mod`): it reports each such entry and why. Errors are [`read_merged`]'s.
pub fn read_resolved(root: &Path, rel: &str) -> Result<Value, Finding> {
    let mut doc = read_merged(root, rel)?;
    if let Some(entries) = doc.as_object_mut() {
        crate::data::resolve_entries(rel, entries);
    }
    Ok(doc)
}

/// [`read_resolved`] for a document a tool holds unsaved: what `read_resolved` of the rebuilt overlay gives once `doc` is saved as
/// the mod's file `rel` (`/` separators, like every `rel` here). `below` is the tree the file is laid over: the overlay as it stands
/// before this file is laid, that is the base, the mods below this one and this mod's other saved files ([`overlay_into`]). Each
/// simpler tree differs in one way. The overlay of only the base and the mods below misses a parent this mod provides itself: a file
/// extending another file of the mod gets `extends unknown`, or the lower layers' version of a parent the mod changes. The overlay
/// that also holds this very file (a tool's project overlay) differs only for this file: a [`MERGED`] file still has the saved
/// entries the document has since dropped, and a file that extends its own id is laid over the saved result rather than the layer
/// below. Unsaved edits to other files are never seen. The overlay's own step lays the document down: a [`MERGED`] file (the weapon
/// tables, `menu/strings.json` ...) is merged key by key into `below`'s, a file with a file-level `extends` is laid over its parent
/// in `below` ([`extends_parent`], [`extend`]: keyed lists, `merge`, `set`, `unset`), any other file stands as it is; then
/// entry-level `extends` resolve as in [`read_resolved`] (an entry that cannot be resolved stays as written, no error). Not applied:
/// what the overlay adds once every mod is laid (a class's inherited [`class_tables`] entries, generated ship art). Not returned:
/// the warnings the overlay reports for the file (a `$remove` or `unset` with nothing to remove; [`extend`] returns them). The error
/// is a [`Finding`] about `rel` with the message the overlay logs when it skips the file (an unknown or unreadable parent, a `set`
/// pointer that does not exist), or a `rel` that leaves `below`.
pub fn resolve_doc(below: &Path, rel: &str, doc: &Value) -> Result<Value, Finding> {
    if Path::new(rel).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err(failure("", format!("{rel}: the path must stay inside the asset folder")));
    }
    let mut out = match crate::modding::lay_json(below, rel, Some(doc), &mut vec![]).map_err(|e| failure(rel, e))? {
        Some((laid, _)) => laid,
        None => doc.clone(),
    };
    if let Some(entries) = out.as_object_mut() {
        crate::data::resolve_entries(rel, entries);
    }
    Ok(out)
}

/// The ship class `id` of `root` as the loader sees it ([`ResolvedShip`], see the module notes). The error is a [`Finding`] about
/// `ships/<id>/ship.json` with the loader's message (an `id` that is not one folder name is refused).
pub fn resolved_ship(root: &Path, id: &str) -> Result<ResolvedShip, Finding> {
    let one_folder = matches!(Path::new(id).components().collect::<Vec<_>>()[..], [std::path::Component::Normal(_)]);
    let file = if one_folder { format!("ships/{id}/ship.json") } else { String::new() };
    crate::data::resolved::resolved_ship(root, id).map_err(|e| failure(&file, e.to_string()))
}

/// `maps/<id>/map.json` of `root`, as [`read_merged`] reads it.
pub fn read_map(root: &Path, id: &str) -> Result<Value, Finding> {
    read_merged(root, &format!("maps/{id}/map.json"))
}

/// The ship class ids `root` offers, sorted: every `ships/<id>/` folder with a `ship.json`, the loader's own list. `root` is the merged
/// view the game plays (a folder [`overlay_into`] built from the import and the mods, or the import itself), so a mod's own ships count.
/// What a mission ship's `type` may name (any other `type` drops the ship, docs/missions.md section 4). The list holds every class the
/// loader loads, bases, islands and asteroids included, and the retail cutscene variants (`_NIS`, `_Wrecked`, ...).
pub fn ship_classes(root: &Path) -> Vec<String> {
    crate::data::ship_ids(root)
}

/// The files of the map folder `dir` that belong to its mission rather than its map, as names inside the folder: `mission.json`, and
/// `media.json` unless the folder has a skirmish `script.json` (which reads `media.json` too, so it stays with the map). Everything
/// else is the map's: `map.json`, `script.json`, `backdrop.png` and `speech/` (the game finds a speech file by its name in any map's
/// folder). What "delete the mission, keep the map" removes (from the mod's folder; the id also leaves `mod.json` `"missions"`).
/// Only looks at whether `script.json` is in `dir`, so pass `maps/<id>/` of the merged root ([`overlay_into`]): a mod's own folder
/// lacks the `script.json` the import or another mod provides.
pub fn mission_files(dir: &Path) -> Vec<&'static str> {
    crate::campaign::mission_files(dir)
}

/// The mission rule schema (every condition and action `Type`, its fields and meaning) as the JSON `--dump-rule-schema` writes.
/// Needs no assets.
pub fn rule_schema() -> Value {
    crate::rules::schema::to_json()
}

/// The JSON Schemas (draft 2020-12) of the files a modder writes, as `(file name, schema)`: `ship.schema.json`, `guns.schema.json`,
/// `bullets.schema.json`, `crew_nodes.schema.json`, `lights.schema.json`, `mod.schema.json`, `map.schema.json`, `mission.schema.json`, `script.schema.json`, `media.schema.json`, `collision.schema.json`, `docks.schema.json`; the files `--dump-schemas <dir>` writes. Generated from the
/// types the loader reads, so they cannot drift from it. Unknown keys stay allowed, as in the loader. No key is `required`: a mod's
/// files are merged over a parent (`extends`, or a retail entry) before the loader reads them, so a partial file is valid; the loader's own
/// validation of the merged result is unchanged. The entry of `guns.json` and `bullets.json` carries `"x-required-new"`, the dotted
/// fields a NEW entry must set (what the loader needs, derived from the same types; see `required_new`); a change to a retail entry
/// needs none. Needs no assets.
///
/// Every property of the ship, guns and bullets schemas carries `"x-origin"`: `"retail"` or `"engine"` (a key the engine adds; the
/// `ENGINE_SHIP_KEYS` / `ENGINE_GUN_KEYS` / `ENGINE_BULLET_KEYS` keys). A ship key the engine fills in when the file leaves it out carries `"x-default-from"`:
/// `model`, `race_and_size`, `navy_cutter`, `hull`, `weapon_panel` or `ship_id` (`data::SHIP_FILLS`); so do the nested keys it fills (`guns` `pos`
/// `rot` `bank` `parent_layer`, `engines` `pos` `rot` `fx` `parent_layer`, `physics` `MinExtents` ...), on their definitions, and the
/// gun keys of `data::GUN_FILLS` (`Can Be Fired While Cloaked`, `lob_cursor`, `lob_marker`: `bullet`; `icon`, `display_name`: `gun_name`). Every other gun or bullet key the loader tolerates missing
/// publishes the loader's value as its `default`.
///
/// For a form: every key of `ship.json` and its parts, of a gun or bullet entry and of `mod.json` has a short `"title"` on the key
/// itself; prose a player reads carries `"x-multiline": true`; each key of a ship, gun or bullet names its form section in
/// `"x-group"`, and the root (the ship's, or `$defs.entry`) lists the sections in order in `"x-groups"` (docs/modding.md "JSON schemas").
/// A string that names another thing (a ship class, a gun, a sound, a string id, ...) carries `"x-ref"`, one of [`REF_KINDS`], on the
/// string itself (on a list's `items` or a table's `additionalProperties` for a list or table of names); docs/data-format.md "Fields that
/// name another thing".
pub fn schemas() -> Vec<(&'static str, Value)> {
    let mut all = crate::data::schemas();
    annotate::all(&mut all);
    all.push(("mod.schema.json", crate::modding::schema()));
    all.push(("map.schema.json", crate::data::map_schema()));
    all.push(("mission.schema.json", crate::data::mission_doc::mission_schema()));
    all.push(("script.schema.json", crate::data::mission_doc::script_schema()));
    all.push(("media.schema.json", crate::data::mission_doc::media_schema()));
    all.push(("collision.schema.json", crate::data::scenery_docs::collision_schema()));
    all.push(("docks.schema.json", crate::data::scenery_docs::docks_schema()));
    for (name, schema) in &mut all {
        // `guns.json` and `bullets.json` entries are merged key by key, so a partial entry is the normal case and no key is `required`;
        // what a NEW entry must set is listed apart, as the non-enforcing annotation `x-required-new` on the entry.
        if matches!(*name, "guns.schema.json" | "bullets.schema.json") {
            let mut list = vec![];
            required_paths(schema, &schema["$defs"]["entry"], "", &mut list);
            schema["$defs"]["entry"]["x-required-new"] = list.into();
        }
        strip_required(schema);
    }
    // `extends`, `set`, `unset` and `merge` are consumed by the overlay merge before the loader reads a ship (docs/modding.md "Extending a file").
    if let Some(props) = all[0].1["properties"].as_object_mut() {
        props.insert("extends".into(), serde_json::json!({"type": "string", "x-origin": "engine", "title": "Based on", "x-group": "Basics", "x-ref": "ship_class", "description": "Not part of the ship: the id of the ship this file extends. The mod merge lays this file over `ships/<id>/ship.json` before the game reads it."}));
        props.insert(
            "set".into(),
            serde_json::json!({"type": "object", "x-origin": "engine", "title": "Set values", "x-group": "Advanced", "description": "Not part of the ship: with `extends`, JSON pointers (`/engines/0/fx`) mapped to the value that replaces what the merge left there; reaches inside arrays."}),
        );
        props.insert(
            "unset".into(),
            serde_json::json!({"type": "array", "items": {"type": "string"}, "x-origin": "engine", "title": "Removed keys", "x-group": "Advanced", "description": "Not part of the ship: with `extends`, JSON pointers (`/tow`, `/guns/Mount_2`) of keys the ship inherits and should not have; they are removed from the merged ship, after `set`."}),
        );
        props.insert(
            "merge".into(),
            serde_json::json!({"type": "object", "x-origin": "engine", "title": "Merge lists", "x-group": "Advanced", "description": "Not part of the ship (PROVISIONAL spelling): with `extends`, a list merged by key instead of replaced, as {\"/crew_nodes\": \"name\"}: the file's list at that pointer changes, adds or (`\"$remove\": true`) removes single entries of the parent's list, matched by that field. Applied before `set`."}),
        );
    }
    // A gun or bullet entry's `extends`, `set` and `unset` are consumed when the merged table is read (`data::extend_entries`).
    for (name, schema) in &mut all {
        let what = match *name {
            "guns.schema.json" => "gun",
            "bullets.schema.json" => "bullet",
            _ => continue,
        };
        if let Some(props) = schema["$defs"]["entry"]["properties"].as_object_mut() {
            let extends = format!(
                "Not part of the {what}: the name of another entry of this file. This entry is laid over that one when the game reads the merged table (objects merge key by key, arrays and values replace), so it holds only what differs. It behaves as that entry whatever its own name (a gun also takes that entry's icon); its shown name stays its own."
            );
            props.insert(
                "extends".into(),
                serde_json::json!({"type": "string", "x-origin": "engine", "title": "Based on", "x-group": "Basics", "x-ref": what, "description": extends}),
            );
            let set = format!(
                "Not part of the {what}: with `extends`, JSON pointers inside this entry (`/visual/muzzles/0`) mapped to the value that replaces what the merge left there; reaches inside arrays."
            );
            props.insert("set".into(), serde_json::json!({"type": "object", "x-origin": "engine", "title": "Set values", "x-group": "Basics", "description": set}));
            let unset = format!(
                "Not part of the {what}: with `extends`, JSON pointers inside this entry (`/SoundName`) of keys it inherits and should not have; they are removed from the merged entry, after `set`."
            );
            props.insert(
                "unset".into(),
                serde_json::json!({"type": "array", "items": {"type": "string"}, "x-origin": "engine", "title": "Removed keys", "x-group": "Basics", "description": unset}),
            );
        }
    }
    for (_, schema) in &mut all {
        annotate::sink_refs(schema);
    }
    all
}

/// The fields (dotted, going into the objects they hold, such as `visual.pivot`) that the loader needs of a whole entry of
/// `data/weapons/guns.json` or `bullets.json` (a file name, or its path); what a new entry must set, since an entry that changes a
/// retail one needs none; and of a whole `ships/<id>/ship.json` (PROVISIONAL list, `data::SHIP_REQUIRED_NEW`) that extends no existing
/// ship. Empty for any other file. The list is the `x-required-new` of the published schema.
pub(crate) fn required_new(file: &str) -> Vec<String> {
    let (name, entry) = match file.rsplit('/').next() {
        Some("guns.json") => ("guns.schema.json", true),
        Some("bullets.json") => ("bullets.schema.json", true),
        Some("ship.json") => ("ship.schema.json", false),
        _ => return vec![],
    };
    schemas()
        .iter()
        .find(|(n, _)| *n == name)
        .and_then(|(_, s)| {
            let list = if entry { &s["$defs"]["entry"]["x-required-new"] } else { &s["x-required-new"] };
            list.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        })
        .unwrap_or_default()
}

/// The `required` paths of an entry schema (before they are stripped), dotted, into the objects named by `$ref`.
fn required_paths(root: &Value, node: &Value, prefix: &str, out: &mut Vec<String>) {
    for k in node["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        out.push(format!("{prefix}{k}"));
    }
    for (k, sub) in node["properties"].as_object().into_iter().flatten() {
        if let Some(def) = sub["$ref"].as_str().and_then(|r| r.strip_prefix("#/$defs/")) {
            required_paths(root, &root["$defs"][def], &format!("{prefix}{k}."), out);
        }
    }
}

/// Removes the `required` keyword from a JSON Schema, wherever it is a keyword (not a property that is itself named `required`).
fn strip_required(node: &mut Value) {
    match node {
        Value::Object(map) => {
            map.remove("required");
            for (key, child) in map.iter_mut() {
                match (key.as_str(), child) {
                    // A table of schemas by name: the names are not keywords, their values are schemas.
                    ("properties" | "$defs" | "definitions" | "patternProperties", Value::Object(table)) => table.values_mut().for_each(strip_required),
                    ("enum" | "const" | "default" | "examples", _) => {}
                    (_, child) => strip_required(child),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_required),
        _ => {}
    }
}

/// Checks a mission's rules like `--check-mission`: `mission` is `mission.json` (or a skirmish map's `script.json`, then `skirmish`
/// is true), `map` and `media` are `map.json` and `media.json` (`Value::Null` when there is none). References to ships, sounds and
/// pictures are not looked up here (that needs the folders: [`check_mission_in`]).
pub fn check_mission(mission: &Value, map: &Value, media: &Value, skirmish: bool) -> Vec<Finding> {
    crate::rules::check::check_with(mission, map, media, skirmish)
}

/// A point in game axes (x starboard, y forward, z up), as the files hold it, to Bevy's axes (x, z, -y): what the loader does with
/// every `pos` (`data::conv`).
pub fn game_to_bevy(p: [f64; 3]) -> bevy::math::Vec3 {
    crate::data::conv(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// The inverse of [`game_to_bevy`]: a Bevy-axes vector as the `[x, y, z]` a file holds.
pub fn bevy_to_game(v: bevy::math::Vec3) -> [f64; 3] {
    [v.x as f64, -v.z as f64, v.y as f64]
}

/// A `rot` triple of a gun mount or a crew node (`ship.json`), as the rotation the loader gives the node (Bevy axes).
pub fn mount_rotation(rot: [f64; 3]) -> bevy::math::Quat {
    crate::data::mount_rotation(rot)
}

/// The tables keyed by ship class (a map object's `type`): `data/collision.json`, `data/docks.json`, `data/scenery.json`,
/// `data/crew_nodes.json`, `data/boarding.json`, `data/lights.json`; all of them [`MERGED`]. A class whose `ship.json` `extends`
/// another and that has no entry of its own in one of them gets the entry of the nearest class up its chain that has one (a `null`
/// entry counts as one); the overlay writes those entries, so a tool reading an overlay sees them.
pub fn class_tables() -> &'static [&'static str] {
    crate::modding::CLASS_TABLES
}

/// The lists of the file `rel` (its path inside the assets, `/` separators: `maps/<id>/map.json`) that an `extends` file merges by
/// key rather than replacing whole, as `(JSON pointer, key field)` pairs: `("/objects", "id")`. Empty for every other file. The very
/// table [`extend`] uses (PROVISIONAL, docs/modding.md "Changing one entry of a list"); a `merge` key in the diff can add lists to it
/// or switch one off, which this table does not show.
pub fn keyed_lists(rel: &str) -> Vec<(&'static str, &'static str)> {
    crate::modding::keyed_defaults(rel).to_vec()
}

/// What an `extends` file `diff` makes of its `parent` (the parsed file it extends), for the file `rel`: the merge the loader runs on
/// a mod file. Objects merge deep, everything else replaces, except the [`keyed_lists`] of `rel` and those the diff names in `merge`,
/// which merge by key (`$remove` drops an entry); then `set` pointers apply, then the object keys named by the `unset` pointers are
/// removed, and `extends`, `merge`, `set` and `unset` are dropped. Returns the merged document and the warnings (a `$remove` of an
/// entry the parent lacks, an `unset` pointer with no key to remove). A `ships/<id>/ship.json` that extends another class also gets
/// the keys `kind`, `takes_owner` and `armed` it does not set (or holds as `null`), with that class's values ([`class_kind`]), and the
/// `model` / `geometry` keys that make its folder files follow `extends` (`"model": "<parent>"` when it has no `model` key, no
/// `model.glb` and no `scene` of its own while its parent's folder has one; the same for `geometry` and `geometry.json`, for a class
/// drawn with its parent's model; a key it would inherit is dropped when its own folder has the file), after `set` and before
/// `unset`. `root` is the asset tree the file is laid over (as [`resolve_doc`]'s `below`), holding the class's own folder files as
/// well as its parent's: they are looked up there (a tree without the mod's own `model.glb` answers as if it had none); other files
/// do not read it. The error is a [`Finding`] about `rel` with the loader's message; the loader then skips the file.
pub fn extend(root: &Path, rel: &str, parent: Value, diff: &Value) -> Result<(Value, Vec<String>), Finding> {
    crate::modding::extend(parent, diff, rel, Some(root)).map_err(|e| failure(rel, e))
}

/// The keyed merge on its own: `entries` merged into the list at the JSON pointer `ptr` of `base`, matched by the field `field`. A
/// matching entry is deep-merged, a new one appended, `{"<field>": k, "$remove": true}` removes one. Returns the warnings; errors as
/// for [`extend`] (about no file: `base` is a document, not a file), and `base` is left as it was then.
pub fn merge_keyed(base: &mut Value, ptr: &str, field: &str, entries: &[Value]) -> Result<Vec<String>, Finding> {
    let mut warnings = vec![];
    crate::modding::merge_keyed(base, ptr, field, entries, &mut warnings).map_err(|e| failure("", e))?;
    Ok(warnings)
}

/// A `rot` of a map object (the nine native matrix values) as the rotation the spawner uses (Bevy axes).
pub use crate::scenario::game_rotation;
/// A map object (`maps/<id>/map.json` `objects` entry: `pos`, `rot`, `type`, optional `scene_origin`) placed in the world: the
/// transform the map spawner gives it (Bevy axes), from `rotation` (see [`game_rotation`]) and `scenery` (the parsed `data/scenery.json`:
/// each type's `scene_origin`, the offset of its scene's root node; docs/re/scenery-placement.md).
pub use crate::scenario::scenery_transform;
/// The fleet formations and the slot offsets of each, in the leader's frame (Bevy axes); `radii` are the ships' bounding-sphere radii.
pub use crate::ship::{Formation, formation_slots};

pub use crate::data::crew_nodes::{CREW_KINDS, crew_kind};

/// The folder of the bundled mods (`mods/`) the game binary `bin` reads when started in `cwd`, besides the player's own.
pub use crate::bundled_mods_dir_for;
/// Whether a map id is a mission of the retail game (`mission01`..`mission13`, `tutorial`, `basic_tutorial`).
pub use crate::campaign::is_retail_mission;
pub use crate::campaign::{human_ship, user_dir};
/// A model's hit layers and hardpoint nodes in game axes ([`class_geometry`] returns them for a class); [`read_model`] reads them
/// from a `.glb`'s bytes (`None` when it is no readable model).
pub use crate::data::derive::{Facts, Layer, Point, read as read_model};
pub use crate::modding::{Installed, MOD_FOLDERS, MOD_FORMAT, ONLY_MOD, installed, installed_in, parse_version};
pub use crate::rules::schema::Equivalence;
pub use crate::setup::{Imported, imported};
pub use crate::ship::DEFAULT_SHIP;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keyed_lists_are_the_loaders_table() {
        assert_eq!(keyed_lists("maps/x/map.json")[0], ("/objects", "id"));
        assert!(keyed_lists("maps/x/mission.json").contains(&("/points", "Name")));
        assert!(keyed_lists("maps/x/script.json").contains(&("/rules", "name")));
        assert!(keyed_lists("ships/A/ship.json").is_empty());
        assert!(keyed_lists("maps/x/other.json").is_empty());
    }

    #[test]
    fn mission_files_keep_media_while_a_skirmish_script_reads_it() {
        let dir = std::env::temp_dir().join(format!("procyon-authoring-mission-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(mission_files(&dir), ["mission.json", "media.json"]);
        std::fs::write(dir.join("script.json"), "{}").unwrap();
        assert_eq!(mission_files(&dir), ["mission.json"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ship_classes_are_the_folders_with_a_ship_json() {
        let root = std::env::temp_dir().join(format!("procyon-authoring-ship-classes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (id, file) in [("Ship_B", "ship.json"), ("Ship_A", "ship.json"), ("Empty", "notes.txt")] {
            std::fs::create_dir_all(root.join("ships").join(id)).unwrap();
            std::fs::write(root.join("ships").join(id).join(file), "{}").unwrap();
        }
        assert_eq!(ship_classes(&root), ["Ship_A", "Ship_B"]);
        assert!(ship_classes(&root.join("nowhere")).is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn extend_merges_keyed_lists_removes_and_sets() {
        let parent = json!({"name": "P", "objects": [{"id": 1, "pos": [0, 0, 0]}, {"id": 2, "pos": [1, 1, 1]}], "tags": ["a", "b"]});
        let diff = json!({"extends": "p", "objects": [{"id": 2, "pos": [9, 9, 9]}, {"id": 1, "$remove": true}, {"id": 3, "pos": [3, 3, 3]}, {"id": 7, "$remove": true}], "set": {"/tags/1": "z"}});
        let (out, warnings) = extend(Path::new(""), "maps/m/map.json", parent.clone(), &diff).unwrap();
        assert_eq!(out["objects"], json!([{"id": 2, "pos": [9, 9, 9]}, {"id": 3, "pos": [3, 3, 3]}]));
        assert_eq!(out["tags"], json!(["a", "z"]));
        assert!(out.get("extends").is_none() && out.get("set").is_none());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        // another file replaces the list whole, unless `merge` names it
        let (out, _) = extend(Path::new(""), "ships/A/ship.json", parent.clone(), &diff).unwrap();
        assert_eq!(out["objects"].as_array().unwrap().len(), 4);
        let by_id = json!({"merge": {"/objects": "id"}, "objects": [{"id": 2, "pos": [5, 5, 5]}]});
        let (out, _) = extend(Path::new(""), "ships/A/ship.json", parent.clone(), &by_id).unwrap();
        assert_eq!(out["objects"], json!([{"id": 1, "pos": [0, 0, 0]}, {"id": 2, "pos": [5, 5, 5]}]));
        // errors are the loader's
        let bad = json!({"set": {"/nope": 1}});
        assert!(extend(Path::new(""), "maps/m/map.json", parent, &bad).unwrap_err().message.contains("does not exist"));
    }

    #[test]
    fn visit_fields_gives_kind_and_pointer_of_every_named_field_and_renames() {
        let mut mission = json!({
            "rules": [{"name": "r", "conditions": [{"Type": "OP Any Of", "Conditions": [{"Type": "Group Destroyed", "Group Name": "Pirates,Flagship"}]}],
                       "actions": [{"Type": "Set Flag Action", "Flag Name": "seen"}]}],
            "tasks": [{"Name": "T", "complete_when": [{"Type": "Group Destroyed", "Group Name": "Pirates"}], "fail_when": []}]
        });
        let mut seen = vec![];
        visit_fields(&mission, &mut |v| seen.push((v.pointer.clone(), v.kind(), v.item_type(), v.role(), v.text.to_string())));
        assert!(
            seen.iter().any(|(p, k, ty, role, t)| p == "/rules/0/conditions/0/Conditions/0/Group Name"
                && *k == "group"
                && ty == &"Group Destroyed"
                && *role == "condition"
                && t == "Pirates,Flagship"),
            "{seen:?}"
        );
        assert!(seen.iter().any(|(p, k, _, role, _)| p == "/rules/0/actions/0/Flag Name" && *k == "flag" && *role == "action"));
        assert!(seen.iter().any(|(p, k, _, _, _)| p == "/tasks/0/complete_when/0/Group Name" && *k == "group"));
        assert_eq!(split_group("Pirates,Flagship"), ("Pirates", Some("Flagship")));
        assert_eq!(split_group("Pirates"), ("Pirates", None));
        // every pointer finds its text back in the document
        visit_fields(&mission, &mut |v| assert_eq!(mission.pointer(&v.pointer).and_then(Value::as_str), Some(v.text)));
        // a rename through the walk
        visit_fields_mut(&mut mission, &mut |v, text| {
            let (group, unit) = split_group(text);
            if v.kind() == "group" && group == "Pirates" {
                *text = unit.map_or_else(|| "Raiders".to_string(), |u| format!("Raiders,{u}"));
            }
        });
        assert_eq!(mission["rules"][0]["conditions"][0]["Conditions"][0]["Group Name"], "Raiders,Flagship");
        assert_eq!(mission["tasks"][0]["complete_when"][0]["Group Name"], "Raiders");
        assert_eq!(mission["rules"][0]["actions"][0]["Flag Name"], "seen");
    }

    #[test]
    fn class_models_are_the_loaders_from_a_value() {
        let root = scratch("class-models");
        for f in ["ships/Ship_A/model.glb", "models/scenery/base_tower.glb"] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), b"glb").unwrap();
        }
        let models = |id: &str, ship: Value| {
            let m = class_models(&root, id, &ship);
            (m.drawn, m.points)
        };
        let own = |s: &str| s.to_string();
        assert_eq!(models("Ship_A", json!({})), (own("ships/Ship_A/model.glb"), own("ships/Ship_A/model.glb")));
        assert_eq!(models("Ship_B", json!({"model": "Ship_A"})), (own("ships/Ship_A/model.glb"), own("ships/Ship_A/model.glb")));
        // a base with no hull model: drawn with its scenery model, and its points come from it unless it has geometry of its own
        let scenery = own("models/scenery/base_tower.glb");
        assert_eq!(models("Base_T", json!({"scene": "base_tower"})), (scenery.clone(), scenery.clone()));
        assert_eq!(models("Base_T", json!({"scene": "base_tower", "geometry": "Ship_A"})), (scenery, own("ships/Base_T/model.glb")));
        assert_eq!(models("Base_T", json!({"scene": "nowhere"})).0, "ships/Base_T/model.glb", "nothing found: the own path");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn plain_data_answers_for_tools() {
        // scenery: the name rule a type with no class gets (`ClassKind::by_name`)
        use crate::scenario::{may_be_armed, scenery_kind, takes_owner};
        assert_eq!(
            (scenery_kind("Base_X"), scenery_kind("Island07"), scenery_kind("Asteroid_Big"), scenery_kind("Ship_A_Wrecked")),
            (SceneryKind::Base, SceneryKind::Island, SceneryKind::Asteroid, SceneryKind::Wreck)
        );
        assert!(takes_owner("Base_X") && takes_owner("Asteroid_Big_Armed") && !takes_owner("Asteroid_Big") && !takes_owner("Island_Volcano_X"));
        assert!(may_be_armed("Island_Volcano_X") && !may_be_armed("Island07") && !may_be_armed("Rock"));
        // gun mounts
        let light = gun_mount(&json!({"Mount Type": "Light   Mount"}));
        assert_eq!((light.mount_type.as_deref(), light.class, light.swappable), (Some("Light Mount"), "Light", true));
        let fixed = gun_mount(&json!({"Mount Type": "Non-Selectable Light Mount"}));
        assert_eq!((fixed.class, fixed.swappable), ("Fixed", false));
        let pd = gun_mount(&json!({"Mount Type": "Light Mount", "Is PointDefense Gun": true}));
        assert!(pd.point_defense && !pd.swappable);
        assert_eq!(gun_mount(&json!({})), GunMount { mount_type: None, class: "", point_defense: false, swappable: true });
        // races
        assert_eq!(Race::PLAYABLE.map(|r| (r.twt(), r.class_name())), [(0, Some("Navy")), (2, Some("Pirate")), (3, Some("Procyon"))]);
        assert_eq!((Race::from_class("Civilian"), Race::from_twt(4)), (None, Race::Unchosen));
        // strings
        assert_eq!(mod_string_id("my-mod", "Silver ship"), "MOD_MY_MOD_SILVER_SHIP");
        assert!(!mod_string_id("x", "y").starts_with(RETAIL_STRING_PREFIX));
        let strings = json!({"IDS_A": "Silver"});
        assert_eq!(
            (shown_ship_name("Ship_Pirate_Silver", Some("IDS_A"), &strings), shown_ship_name("Ship_Pirate_Silver", Some("IDS_B"), &strings)),
            ("Silver".into(), "Pirate Silver".into())
        );
    }

    #[test]
    fn the_lobby_check_gives_rows_opponent_and_reasons() {
        let map = json!({"skirmish": true, "players": [{"playable": true, "team": 0}, {"playable": false}, {"playable": true, "team": 1}, {"playable": true, "team": 0}],
            "ships": [{"type": "Ship_A", "player": 0}, {"type": "Ship_A", "player": 2}]});
        let c = lobby_check(&map);
        assert_eq!((c.listed, c.rows.as_slice(), c.opponent, c.without_ships.as_slice()), (true, &[0, 2, 3][..], true, &[3][..]));
        assert_eq!(c.problems.len(), 1, "{:?}", c.problems);
        assert_eq!(c.problems[0].0.pointer(), "/players/3");
        // one team, open map: no opponent; free-for-all (no teams): everyone is an opponent
        let same = json!({"skirmish": true, "assemble": true, "players": [{"playable": true, "team": 0}, {"playable": true, "team": 0}], "teams": [{"race": 0}]});
        assert!(!lobby_check(&same).opponent && lobby_check(&same).problems[0].1.contains("no opponent"));
        let ffa = json!({"skirmish": true, "assemble": true, "players": [{"playable": true, "team": 0}, {"playable": true, "team": 0}]});
        assert!(lobby_check(&ffa).opponent && lobby_check(&ffa).problems.is_empty());
        // a campaign map is not listed (#939; `skirmish` is no longer read): rows are read, no reasons
        let unlisted = lobby_check(&json!({"campaign": true, "skirmish": true, "players": []}));
        assert!(!unlisted.listed && unlisted.campaign && unlisted.problems.is_empty());
        // the folder's mission.json (#1041): without `campaign` it makes a campaign map; with or without, the lobby never lists it
        let plain = json!({"players": [{"playable": true}, {"playable": true}]});
        let (map_only, mission) = (lobby_check_folder(&plain, false), lobby_check_folder(&plain, true));
        assert!(map_only.listed && !map_only.campaign && map_only == lobby_check(&plain));
        assert!(!mission.listed && mission.campaign && mission.problems.is_empty());
        let not_campaign = lobby_check_folder(&json!({"campaign": false, "players": []}), true);
        assert!(!not_campaign.listed && !not_campaign.campaign && not_campaign.problems.is_empty());
    }

    #[test]
    fn merge_keyed_alone() {
        let mut base = json!({"rules": [{"name": "a", "x": 1}]});
        let w = merge_keyed(&mut base, "/rules", "name", &[json!({"name": "a", "x": 2}), json!({"name": "b"}), json!({"name": "c", "$remove": true})]).unwrap();
        assert_eq!(base["rules"], json!([{"name": "a", "x": 2}, {"name": "b"}]));
        assert_eq!(w.len(), 1);
        assert!(merge_keyed(&mut base, "/rules", "name", &[json!({"x": 1})]).is_err());
    }

    #[test]
    fn scenery_is_placed_as_the_spawner_places_it() {
        let scenery = json!({"Rock": {"scene_origin": [0, 0, 4]}});
        let object = json!({"type": "Rock", "pos": [10, 20, 30], "rot": [0, 1, 0, -1, 0, 0, 0, 0, 1]});
        let q = game_rotation(&object["rot"]);
        let tf = scenery_transform(&object, q, &scenery);
        let origin = bevy::math::Vec3::Y * 4.0;
        assert!((tf.translation - (game_to_bevy([10.0, 20.0, 30.0]) - q * origin)).length() < 1e-4);
        // a quarter turn about game z: the game's +y (forward) leads to Bevy's -z
        assert!((q * bevy::math::Vec3::NEG_Z - bevy::math::Vec3::X).length() < 1e-4 || (q * bevy::math::Vec3::NEG_Z + bevy::math::Vec3::X).length() < 1e-4);
        // a missing rot is the identity
        assert!(game_rotation(&json!(null)).angle_between(bevy::math::Quat::IDENTITY) < 1e-5);
    }

    #[test]
    fn formations_give_one_slot_per_ship() {
        let slots = formation_slots(Formation::Column, &[10.0, 5.0, 5.0]);
        assert_eq!(slots.len(), 3);
        assert_eq!(slots[0], bevy::math::Vec3::ZERO);
        assert!(slots[1].z > 0.0 && slots[2].z > slots[1].z);
        assert_eq!(Formation::BUTTONS.len(), 6);
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procyon-authoring-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn overlay_into_writes_only_into_the_chosen_folder() {
        let dir = scratch("overlay");
        let (base, m, out) = (dir.join("assets"), dir.join("mod"), dir.join("mine"));
        for d in [base.join("data"), m.join("data")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("data/a.json"), r#"{"x": 1, "y": 1}"#).unwrap();
        std::fs::write(base.join("data/b.json"), "{}").unwrap();
        std::fs::write(m.join("data/a.json"), r#"{"x": 2}"#).unwrap();
        let report = overlay_into(&base, &[m], &out).unwrap();
        assert_eq!(report.mods.len(), 1);
        let merged: Value = serde_json::from_str(&std::fs::read_to_string(out.join("data/a.json")).unwrap()).unwrap();
        assert_eq!(merged["x"].as_i64(), Some(2), "the mod's file wins");
        assert!(out.join("data/b.json").is_file(), "base files not touched by the mod are visible in the overlay");
        // the game's default overlay location (<base>/../local/overlay) is untouched, and so is the base
        assert!(!base.join("../local").exists());
        assert_eq!(std::fs::read_to_string(base.join("data/a.json")).unwrap(), r#"{"x": 1, "y": 1}"#);
        let mut entries: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        entries.sort();
        assert_eq!(entries, ["assets", "mine", "mod"]);
        // building again replaces it; a folder with somebody's files is refused and kept
        overlay_into(&base, &[dir.join("mod")], &out).unwrap();
        let theirs = dir.join("theirs");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("notes.txt"), "mine").unwrap();
        assert!(overlay_into(&base, &[dir.join("mod")], &theirs).is_err());
        assert!(theirs.join("notes.txt").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_merged_reads_the_tools_overlay_and_names_the_mods_own_file() {
        let dir = scratch("read-merged");
        let (base, m, out) = (dir.join("assets"), dir.join("mymod"), dir.join("mine"));
        std::fs::create_dir_all(base.join("maps/red")).unwrap();
        std::fs::create_dir_all(base.join("ships/S")).unwrap();
        std::fs::create_dir_all(m.join("ships/S")).unwrap();
        std::fs::write(base.join("maps/red/map.json"), r#"{"name": "Red"}"#).unwrap();
        std::fs::write(base.join("ships/S/ship.json"), r#"{"core_hp": 100, "race": "navy"}"#).unwrap();
        std::fs::write(m.join("ships/S/ship.json"), r#"{"extends": "S", "core_hp": 5}"#).unwrap();
        overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
        assert_eq!(read_map(&out, "red").unwrap()["name"], "Red", "base files are visible in the overlay");
        let ship = read_merged(&out, "ships/S/ship.json").unwrap();
        assert_eq!((ship["core_hp"].as_i64(), ship["race"].as_str()), (Some(5), Some("navy")), "the merged file");
        assert_eq!(read_merged(&base, "maps/red/map.json").unwrap()["name"], "Red", "a base folder reads too");
        // a missing file and a file that is not JSON are errors (a Finding about the file) naming the file
        let error = read_map(&out, "nowhere").unwrap_err();
        assert!((error.level, error.file.as_str()) == (Level::Error, "maps/nowhere/map.json") && error.message.contains("maps/nowhere/map.json"), "{error:?}");
        std::fs::create_dir_all(out.join("data")).unwrap();
        std::fs::write(out.join("data/bad2.json"), "not json").unwrap();
        let error = read_merged(&out, "data/bad2.json").unwrap_err();
        assert!(error.file == "data/bad2.json" && error.message.contains("column"), "{error:?}");
        assert_eq!(String::from(error.clone()), error.message, "a tool's `?` into a String gets the message");
        // a merged copy names the mod's own file as its source, and the mod
        std::fs::write(m.join("ships/S/ship.json"), r#"{"extends": "S", "core_hp": 5}"#).unwrap();
        overlay_into(&base, std::slice::from_ref(&m), &out).unwrap();
        let context = crate::data::asset_context(&out.join("ships/S/ship.json"));
        assert!(context.contains(&format!("(source {}", std::fs::canonicalize(m.join("ships/S/ship.json")).unwrap().display())), "{context}");
        assert_eq!(crate::data::mod_of(&out.join("ships/S/ship.json")).as_deref(), Some("mymod"));
        // nothing outside the root, and the game's shared overlay was not built
        assert!(read_merged(&out, "../assets/maps/red/map.json").is_err());
        assert!(read_merged(&out, "/etc/hostname").is_err_and(|f| f.file.is_empty()), "a refused path is no file of the tree");
        assert_eq!(resolved_ship(&out, "Nobody").unwrap_err().file, "ships/Nobody/ship.json");
        assert!(resolved_ship(&out, "../S").unwrap_err().file.is_empty());
        assert!(!base.join("../local").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn read_resolved_resolves_entry_extends_and_resolve_doc_is_what_saving_gives() {
        let dir = scratch("resolved");
        let put = |root: &Path, rel: &str, v: &Value| {
            std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
            std::fs::write(root.join(rel), v.to_string()).unwrap();
        };
        let (base, lower) = (dir.join("assets"), dir.join("lower"));
        put(&base, "data/weapons/guns.json", &json!({"$schema": "x", "Gun_M": {"visual": "Mortar", "Mount Type": "Heavy", "Range": 5}}));
        put(&base, "data/weapons/bullets.json", &json!({"Shot": {"lifetime": 4, "damage": 2}}));
        put(&base, "ships/Ship_A/ship.json", &json!({"points": 10, "tow": true, "crew_nodes": [{"name": "a", "hp": 1}]}));
        put(&base, "ships/Ship_A/geometry.json", &json!({}));
        std::fs::write(base.join("ships/Ship_A/model.glb"), b"").unwrap();
        put(&base, "maps/red/map.json", &json!({"name": "Red", "objects": [{"id": "o1", "type": "Rock"}, {"id": "o2", "type": "Rock"}]}));
        put(&lower, "data/weapons/guns.json", &json!({"Gun_L": {"extends": "Gun_M", "Range": 6}}));

        // read_resolved: entry-level `extends` of the weapon tables, nothing for other files
        let below = dir.join("below");
        overlay_into(&base, std::slice::from_ref(&lower), &below).unwrap();
        let guns = read_resolved(&below, "data/weapons/guns.json").unwrap();
        assert_eq!(guns["Gun_L"], json!({"visual": "Mortar", "Mount Type": "Heavy", "Range": 6}));
        assert!(guns.get("$schema").is_none() && read_merged(&below, "data/weapons/guns.json").unwrap().get("$schema").is_some());
        assert_eq!(read_resolved(&below, "ships/Ship_A/ship.json").unwrap(), read_merged(&below, "ships/Ship_A/ship.json").unwrap());
        assert!(read_resolved(&below, "../assets/maps/red/map.json").is_err() && read_resolved(&below, "maps/nowhere/map.json").is_err());

        let docs = [
            // a merged table: a new entry based on one of the base, another on one of the mod below, and a change to a parent
            ("data/weapons/guns.json", json!({"Gun_N": {"extends": "Gun_L", "Mount Type": "Light"}, "Gun_M": {"Range": 9}, "Gun_Q": {"extends": "Gun_M", "unset": ["/visual"]}})),
            ("data/weapons/bullets.json", json!({"Shot2": {"extends": "Shot", "set": {"/damage": 3}}, "Lost": {"extends": "Nowhere"}})),
            // a file-level `extends` with `set` and `unset`
            ("ships/Ship_B/ship.json", json!({"extends": "Ship_A", "set": {"/points": 3}, "unset": ["/tow"], "speed": 2})),
            // a copy of a class with a model.glb and a geometry.json: the merge writes the `model` and `geometry` keys (#935)
            ("ships/Ship_C/ship.json", json!({"extends": "Ship_A"})),
            // a file extending its own id extends the layer below
            ("ships/Ship_A/ship.json", json!({"extends": "Ship_A", "points": 4})),
            // a keyed list
            ("maps/red/map.json", json!({"extends": "red", "objects": [{"id": "o2", "type": "Tree"}, {"id": "o1", "$remove": true}]})),
            // a whole file
            ("maps/blue/map.json", json!({"name": "Blue", "objects": []})),
        ];
        for (i, (rel, doc)) in docs.iter().enumerate() {
            let (m, after) = (dir.join(format!("mod{i}")), dir.join(format!("after{i}")));
            put(&m, rel, doc);
            overlay_into(&base, &[lower.clone(), m], &after).unwrap();
            let saved = read_resolved(&after, rel).unwrap();
            assert_eq!(resolve_doc(&below, rel, doc).unwrap(), saved, "{rel}");
        }
        let guns = resolve_doc(&below, "data/weapons/guns.json", &docs[0].1).unwrap();
        assert_eq!(guns["Gun_N"], json!({"visual": "Mortar", "Mount Type": "Light", "Range": 6}), "a chain through the mod below");
        assert_eq!((guns["Gun_M"]["Range"].as_i64(), guns["Gun_Q"].get("visual")), (Some(9), None), "merged into the table below, `unset` applies");
        assert_eq!(resolve_doc(&below, "data/weapons/bullets.json", &docs[1].1).unwrap()["Lost"], json!({"extends": "Nowhere"}), "left as written");
        let ship = resolve_doc(&below, "ships/Ship_B/ship.json", &docs[2].1).unwrap();
        assert_eq!((ship["points"].as_i64(), ship.get("tow"), ship.get("unset"), ship["speed"].as_i64()), (Some(3), None, None, Some(2)));
        let copy = resolve_doc(&below, "ships/Ship_C/ship.json", &docs[3].1).unwrap();
        assert_eq!((&copy["model"], &copy["geometry"]), (&json!("Ship_A"), &json!("Ship_A")));
        // the errors the overlay skips the file for
        assert!(resolve_doc(&below, "ships/Ship_C/ship.json", &json!({"extends": "Ship_Nope"})).unwrap_err().message.contains("Ship_Nope"));
        assert!(resolve_doc(&below, "ships/Ship_C/ship.json", &json!({"extends": "Ship_A", "set": {"/no/where": 1}})).unwrap_err().message.contains("/no/where"));
        assert!(resolve_doc(&below, "../x.json", &json!({})).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn base_assets_creates_nothing() {
        let found = base_assets();
        // asking again changes nothing, and a folder that was not there is still not there
        assert_eq!(base_assets(), found);
        if let Some(dir) = crate::find_base_assets() {
            assert_eq!(dir.is_dir(), found.is_some());
        }
    }

    #[test]
    fn the_schema_in_process_is_what_the_flag_writes() {
        let dir = scratch("schema");
        let path = dir.join("schema.json");
        let args = ["game".to_string(), "--dump-rule-schema".into(), path.to_string_lossy().into_owned()];
        assert_eq!(crate::rules::cli::dump_schema(&args), Some(0));
        let written: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written, rule_schema());
        assert!(!ENGINE_VERSION.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Paths of the keys of `value` that `schema` does not list.
    fn unknown(schema: &Value, value: &Value) -> Vec<String> {
        unknown_keys(schema, value).into_iter().map(|(path, _)| path).collect()
    }

    #[test]
    fn the_rule_report_parses_what_the_game_writes() {
        let text = r#"{"mission": "mission01", "outcome": "victory", "play_time": 61.5, "rules": [
            {"name": "Start", "fired": true, "runs": 1, "first_run": 0.5, "last_run": 0.5, "active": true},
            {"name": "Never", "fired": false, "runs": 0, "active": false}]}"#;
        let report: RuleReport = serde_json::from_str(text).unwrap();
        assert_eq!((report.outcome, report.rules[1].first_run, report.rules[1].active), (RuleReportOutcome::Victory, None, false));
        assert_eq!(report.version, 1, "a report from before the field has the first layout");
        let written = serde_json::to_value(crate::rules::Script::new(&json!({"players": []}), json!({})).rule_report("m", RuleReportOutcome::Quit)).unwrap();
        assert_eq!(written["version"], RULE_REPORT_VERSION, "the game writes the current layout version");
    }

    #[test]
    fn schemas_are_2020_12_for_every_file_a_modder_writes() {
        let all = schemas();
        let names: Vec<_> = all.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            names,
            [
                "ship.schema.json",
                "guns.schema.json",
                "bullets.schema.json",
                "crew_nodes.schema.json",
                "lights.schema.json",
                "mod.schema.json",
                "map.schema.json",
                "mission.schema.json",
                "script.schema.json",
                "media.schema.json",
                "collision.schema.json",
                "docks.schema.json"
            ]
        );
        for (name, schema) in &all {
            let text = serde_json::to_string(schema).unwrap();
            let back: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(back["$schema"], "https://json-schema.org/draft/2020-12/schema", "{name}");
            assert!(schema.get("additionalProperties") != Some(&Value::Bool(false)), "{name}: unknown keys stay allowed");
        }
        let ship = &all[0].1;
        assert!(ship["properties"]["tow"]["description"].as_str().unwrap().contains("tow line"));
        assert!(ship["properties"]["core_hp"]["description"].as_str().unwrap().contains("Core hit points"));
        assert!(ship["properties"]["$schema"].is_object(), "an editor may write the $schema key");
        assert!(all[5].1["properties"]["requires"]["description"].as_str().unwrap().contains("mods"));
    }

    /// The definition a property's schema points to, or the property itself.
    fn resolve<'a>(root: &'a Value, node: &'a Value) -> &'a Value {
        fn find(v: &Value) -> Option<&str> {
            match v {
                Value::Object(m) => m.get("$ref").and_then(Value::as_str).or_else(|| m.iter().filter(|(k, _)| !k.starts_with("x-")).find_map(|(_, v)| find(v))),
                Value::Array(a) => a.iter().find_map(find),
                _ => None,
            }
        }
        find(node).and_then(|r| r.strip_prefix("#/$defs/")).map_or(node, |n| &root["$defs"][n])
    }

    /// Every `x-ref` (docs/data-format.md "Fields that name another thing") is a kind of [`REF_KINDS`] and sits on a string, every kind
    /// is used, and each field #932 and #257 step 3 name carries its kind.
    #[test]
    fn every_reference_marker_is_a_known_kind_on_a_string() {
        fn walk(node: &Value, at: String, out: &mut Vec<(String, Value, Value)>) {
            match node {
                Value::Object(m) => {
                    if let Some(kind) = m.get("x-ref") {
                        let ty = if m.contains_key("$ref") { json!("$ref") } else { m.get("type").cloned().unwrap_or(Value::Null) };
                        out.push((at.clone(), kind.clone(), ty));
                    }
                    m.iter().for_each(|(k, v)| walk(v, format!("{at}/{k}"), out));
                }
                Value::Array(items) => items.iter().enumerate().for_each(|(i, v)| walk(v, format!("{at}/{i}"), out)),
                _ => {}
            }
        }
        let all = schemas();
        let mut used = std::collections::BTreeSet::new();
        for (name, schema) in &all {
            let mut found = vec![];
            walk(schema, String::new(), &mut found);
            for (at, kind, ty) in found {
                let kind = kind.as_str().unwrap_or_else(|| panic!("{name}{at}: x-ref {kind}"));
                assert!(REF_KINDS.contains(&kind), "{name}{at}: unknown x-ref {kind}");
                // on the value itself (a name, or `map.json`'s race number; a table of any value: no type), never on a list, a
                // table or a `$ref`
                let types: Vec<&Value> = ty.as_array().map_or(vec![&ty], |t| t.iter().collect());
                assert!(types.iter().all(|t| !["array", "object", "$ref"].contains(&t.as_str().unwrap_or_default())), "{name}{at}: x-ref {kind} on type {ty}");
                used.insert(kind.to_string());
            }
        }
        let rules = rule_schema();
        for k in rules["kinds"].as_array().unwrap() {
            if let Some(kind) = k.get("x-ref") {
                assert!(REF_KINDS.contains(&kind.as_str().unwrap()), "rule kind {k}");
                used.insert(kind.as_str().unwrap().to_string());
            }
        }
        assert_eq!(used, REF_KINDS.iter().map(|k| k.to_string()).collect(), "a kind no field uses");
        let rule_ref = |name: &str| rules["kinds"].as_array().unwrap().iter().find(|k| k["name"] == name).unwrap().get("x-ref").cloned();
        assert_eq!(
            [rule_ref("message"), rule_ref("speech_event"), rule_ref("ship_name"), rule_ref("team"), rule_ref("group")],
            [Some(json!("message")), Some(json!("speech")), Some(json!("ship_name")), Some(json!("team")), None]
        );

        // The marker of a field: `*` steps into a table's values or a list's items, a number into a fixed list's place.
        let find = |name: &str| &all.iter().find(|(n, _)| *n == name).unwrap().1;
        let marker = |file: &str, path: &str| {
            let root = find(file);
            let mut node = if matches!(file, "guns.schema.json" | "bullets.schema.json") { &root["$defs"]["entry"] } else { root };
            for (i, seg) in path.split('.').enumerate() {
                node = match seg {
                    "*" => node.get("items").or_else(|| node.get("additionalProperties")).unwrap_or(&Value::Null),
                    _ if seg.parse::<usize>().is_ok() => &node["prefixItems"][seg.parse::<usize>().unwrap()],
                    _ if i == 0 => &node["properties"][seg],
                    _ => &resolve(root, node)["properties"][seg],
                };
            }
            node["x-ref"].as_str().unwrap_or_else(|| panic!("{file} {path}: no x-ref in {node}")).to_string()
        };
        let expect = [
            ("ship.schema.json", "extends", "ship_class"),
            ("ship.schema.json", "model", "ship_class"),
            ("ship.schema.json", "geometry", "ship_class"),
            ("ship.schema.json", "scene", "model"),
            ("ship.schema.json", "guns.*.gun", "gun"),
            ("ship.schema.json", "race", "race"),
            ("ship.schema.json", "display_name", "string_id"),
            ("ship.schema.json", "icon", "ship_icon"),
            ("ship.schema.json", "engine_snd.*", "sound"),
            ("ship.schema.json", "sections.*.debris.model", "model"),
            ("guns.schema.json", "extends", "gun"),
            ("guns.schema.json", "BulletTypeName_Primary", "bullet"),
            ("guns.schema.json", "MuzzleFlashEffect", "effect"),
            ("guns.schema.json", "SoundName", "sound"),
            ("guns.schema.json", "visual.barrel", "model"),
            ("guns.schema.json", "icon", "sprite"),
            ("guns.schema.json", "lob_cursor.*", "sprite"),
            ("guns.schema.json", "lob_marker.*", "model"),
            ("bullets.schema.json", "extends", "bullet"),
            ("bullets.schema.json", "glb", "model"),
            ("bullets.schema.json", "hit_fx", "effect"),
            ("bullets.schema.json", "impact_snd.*.*", "sound"),
            ("bullets.schema.json", "ricochet_snd.*", "sound"),
            ("bullets.schema.json", "travel_snd.0", "sound"),
            ("map.schema.json", "objects.*.type", "scenery_type"),
            ("map.schema.json", "objects.*.scene", "model"),
            ("map.schema.json", "sky", "sky"),
            ("map.schema.json", "mines.*.type", "bullet"),
            ("map.schema.json", "players.*.race", "fleet_type"),
            ("map.schema.json", "nebulae.*.storm.effect", "effect"),
            ("map.schema.json", "victory.*.winner", "team"),
            ("mission.schema.json", "tasks.*.team", "team"),
            ("map.schema.json", "victory.*.end.winner", "string_id"),
            ("map.schema.json", "victory.*.end.loser", "string_id"),
            ("map.schema.json", "extends", "map"),
            ("mission.schema.json", "victory_message", "message"),
            ("mission.schema.json", "defeat_message", "message"),
            ("mission.schema.json", "ships.*.type", "ship_class"),
            ("script.schema.json", "victory_message", "message"),
            ("media.schema.json", "speech.*.file", "sound"),
            ("media.schema.json", "speech.*.face", "sprite"),
        ];
        for (file, path, kind) in expect {
            assert_eq!(marker(file, path), kind, "{file} {path}");
        }
    }

    #[test]
    fn every_key_a_modder_edits_has_a_title_on_the_key_itself() {
        let all = schemas();
        let find = |name: &str| &all.iter().find(|(n, _)| *n == name).unwrap().1;
        let (ship, guns, bullets, manifest) = (find("ship.schema.json"), find("guns.schema.json"), find("bullets.schema.json"), find("mod.schema.json"));
        let titled = |root: &Value, props: &Value, what: &str| {
            for (k, v) in props.as_object().unwrap() {
                let title = v["title"].as_str().unwrap_or_default();
                assert!(!title.is_empty() && title.len() <= 32, "{what} `{k}` has no short title: {title:?}");
                // a key holding another type keeps its own title next to the `$ref`, never only the type's
                let def = resolve(root, v);
                if !std::ptr::eq(def, v) {
                    assert_ne!(def["title"].as_str(), Some(title), "{what} `{k}`");
                }
            }
        };
        titled(ship, &ship["properties"], "ship");
        titled(guns, &guns["$defs"]["entry"]["properties"], "gun");
        titled(bullets, &bullets["$defs"]["entry"]["properties"], "bullet");
        for (k, v) in bullets["$defs"]["entry"]["properties"].as_object().unwrap() {
            assert!(v["description"].as_str().is_some_and(|d| !d.is_empty()), "bullet `{k}` has no description");
        }
        titled(manifest, &manifest["properties"], "mod.json");
        for part in ["physics", "sections", "guns", "engines", "wakes", "flags", "sphere", "tow", "crew_nodes", "lights"] {
            let def = resolve(ship, &ship["properties"][part]);
            titled(ship, &def["properties"], part);
        }
        titled(guns, &resolve(guns, &guns["$defs"]["entry"]["properties"]["visual"])["properties"], "visual");
        // the typed blocks (#257 step 3): a form, not raw JSON
        titled(guns, &resolve(guns, &guns["$defs"]["entry"]["properties"]["beam"])["properties"], "beam");
        for block in ["blast", "mine"] {
            titled(bullets, &resolve(bullets, &bullets["$defs"]["entry"]["properties"][block])["properties"], block);
        }
        let travel = &bullets["$defs"]["entry"]["properties"]["travel_snd"];
        assert_eq!(
            travel["prefixItems"].as_array().map(|items| items.iter().map(|i| i["title"].clone()).collect::<Vec<_>>()),
            Some(vec![json!("Sound"), json!("Volume"), json!("Range")]),
            "{travel}"
        );
        assert_eq!(resolve(ship, &ship["properties"]["physics"])["properties"]["MaxSpeed"]["title"], "Top speed");
        assert_eq!(guns["$defs"]["entry"]["properties"]["TimeBetweenBursts"]["title"], "Reload time");
        for props in [&ship["properties"], &guns["$defs"]["entry"]["properties"], &bullets["$defs"]["entry"]["properties"]] {
            assert_eq!(props["extends"]["title"], "Based on", "the maintainer's wording for `extends`");
        }
        // the long-text hint: on the prose a player reads, not on names
        assert_eq!(manifest["properties"]["description"]["x-multiline"], true);
        assert_eq!(find("map.schema.json")["properties"]["description"]["x-multiline"], true);
        assert!(manifest["properties"]["name"].get("x-multiline").is_none());
    }

    /// A new ship's required keys are ones the loader would fill in: the schema says both (docs/data-format.md "Where a missing key
    /// comes from"), and `--check-mod` is what refuses the fill for a new ship.
    #[test]
    fn every_key_a_new_ship_must_state_also_says_what_the_loader_would_use() {
        let all = schemas();
        let ship = &all[0].1;
        for key in required_new("ships/X/ship.json") {
            let mut parts = key.split('.');
            let top = &ship["properties"][parts.next().unwrap()];
            let node = parts.next().map_or(top, |sub| &resolve(ship, top)["properties"][sub]);
            assert!(node.get("default").is_some() || node.get("x-default-from").is_some(), "{key}: {node}");
        }
        assert_eq!(resolve(ship, &ship["properties"]["physics"])["properties"]["Mass"]["default"], 4000.0);
    }

    /// The `default` a gun or bullet key publishes is what the loader uses when the key is left out, and only a key the loader
    /// tolerates missing has one.
    #[test]
    fn gun_and_bullet_defaults_are_the_loaders() {
        let all = schemas();
        let (guns, bullets) = (&all[1].1["$defs"]["entry"], &all[2].1["$defs"]["entry"]);
        let default = |entry: &Value, k: &str| entry["properties"][k]["default"].clone();
        let f = |entry: &Value, k: &str| default(entry, k).as_f64().unwrap_or_else(|| panic!("{k} publishes no number")) as f32;
        let b = |entry: &Value, k: &str| default(entry, k).as_bool().unwrap_or_else(|| panic!("{k} publishes no bool"));
        // a gun with only what a new one must set, plus a fire sound and lobbing so their defaults are used
        let mut gun = json!({"visual": {"pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "SoundName": "s", "Is Lobbing Gun": true});
        for k in required_new("data/weapons/guns.json").iter().filter(|k| !k.contains('.') && *k != "visual") {
            gun[k.as_str()] = if k == "BulletTypeName_Primary" {
                json!("B")
            } else if k == "BulletAffectedByGravity" {
                json!(false)
            } else {
                json!(1)
            };
        }
        let g = crate::data::gun_from_value("G", gun.clone()).unwrap();
        // `Can Be Fired While Cloaked` (`x-default-from: bullet`) follows the bullet when left out
        assert!(!g.cloak_fire, "an ordinary shell's gun does not fire cloaked");
        gun["BulletTypeName_Primary"] = json!("Bullet_Gattling");
        assert!(crate::data::gun_from_value("G", gun.clone()).unwrap().cloak_fire, "a gatling fires cloaked");
        gun["BulletTypeName_Primary"] = json!("B");
        assert_eq!(g.ricochet, ["EffectiveRange", "LongRange", "MaximumRange"].map(|r| f(guns, &format!("{r}_RicochetFactor"))));
        let sound = g.sound.unwrap();
        assert_eq!((sound.1, sound.2), (f(guns, "SoundVolume"), f(guns, "SoundMaxDistance")));
        assert_eq!(g.lob, Some(f(guns, "LobAngle")));
        assert_eq!(g.point_defense, b(guns, "Is PointDefense Gun"));
        assert_eq!(g.torpedo_launcher, b(guns, "Is TorpedoLauncher Gun"));
        assert_eq!(g.dev_per_shot, b(guns, "CalculateAccuracyDeviationDuringBurst"));
        // without the flag, a gun does not lob: the published `false`
        assert!(!b(guns, "Is Lobbing Gun"));
        let bullet = json!({"lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {}, "damage": {}});
        let def = crate::data::bullet_from_value("B", bullet).unwrap();
        assert_eq!(def.hitpoints, f(bullets, "hitpoints"));
        assert_eq!(def.detonate, b(bullets, "detonate"), "not set off by a click unless asked");
        // no required key has a default, and nothing else publishes a number or flag the loader does not use
        let mut with: Vec<String> = vec![];
        for (entry, file) in [(guns, "data/weapons/guns.json"), (bullets, "data/weapons/bullets.json")] {
            let required = required_new(file);
            for (k, v) in entry["properties"].as_object().unwrap() {
                if v.get("default").is_some_and(|d| !d.is_null()) {
                    assert!(!required.contains(k), "{k} is required and has a default");
                    with.push(k.clone());
                }
            }
        }
        with.sort();
        assert_eq!(with.len(), 12, "{with:?}");
    }

    #[test]
    fn every_key_of_a_ship_gun_and_bullet_is_in_one_of_the_documents_groups() {
        let all = schemas();
        let (ship, guns, bullets) = (&all[0].1, &all[1].1, &all[2].1);
        for (what, object) in [("ship", ship), ("gun", &guns["$defs"]["entry"]), ("bullet", &bullets["$defs"]["entry"])] {
            let order: Vec<&str> = object["x-groups"].as_array().unwrap_or_else(|| panic!("{what} has no x-groups")).iter().map(|g| g.as_str().unwrap()).collect();
            assert_eq!(order.first(), Some(&"Basics"), "{what}");
            let mut used = vec![];
            for (k, v) in object["properties"].as_object().unwrap() {
                let group = v["x-group"].as_str().unwrap_or_else(|| panic!("{what} `{k}` has no x-group"));
                assert!(order.contains(&group), "{what} `{k}`: {group} is not in x-groups {order:?}");
                used.push(group);
            }
            assert!(order.iter().all(|g| used.contains(g)), "{what}: an empty group in {order:?}");
        }
        assert_eq!(ship["properties"]["core_hp"]["x-group"], "Combat");
        assert_eq!(guns["$defs"]["entry"]["properties"]["LongRange_Range"]["x-group"], "Range and accuracy");
        assert_eq!(bullets["$defs"]["entry"]["properties"]["physics"]["x-group"], "Flight");
    }

    #[test]
    fn schema_annotations_equal_the_engine_constants_and_the_fill_table() {
        use crate::data::{ENGINE_BULLET_KEYS, ENGINE_GUN_KEYS, ENGINE_SHIP_KEYS, SHIP_FILLS};
        let all = schemas();
        let (ship, guns, bullets) = (&all[0].1, &all[1].1, &all[2].1);
        let origins = |props: &Value| -> (Vec<String>, Vec<String>) {
            let (mut engine, mut retail) = (vec![], vec![]);
            for (k, v) in props.as_object().unwrap() {
                match v["x-origin"].as_str() {
                    Some("engine") => engine.push(k.clone()),
                    Some("retail") => retail.push(k.clone()),
                    other => panic!("{k} has x-origin {other:?}"),
                }
            }
            engine.sort();
            (engine, retail)
        };
        let (engine, retail) = origins(&ship["properties"]);
        let mut want: Vec<String> = ENGINE_SHIP_KEYS.iter().map(|s| s.to_string()).chain(["$schema", "set", "unset", "merge"].map(String::from)).collect();
        want.sort();
        assert_eq!(engine, want, "the ship keys marked engine are ENGINE_SHIP_KEYS (plus the file-only `$schema`, `set`, `unset` and `merge`)");
        assert!(["race", "core_hp", "sections", "guns", "physics"].iter().all(|k| retail.contains(&k.to_string())), "{retail:?}");
        let (engine, retail) = origins(&guns["$defs"]["entry"]["properties"]);
        let mut want: Vec<String> = ENGINE_GUN_KEYS.iter().map(|s| s.to_string()).chain(["extends", "set", "unset"].map(String::from)).collect();
        want.sort();
        assert_eq!(engine, want, "only `beam` is ours (plus the entry merge's `extends`, `set` and `unset`)");
        assert!(retail.contains(&"MuzzleSpeed".to_string()));
        let (engine, retail) = origins(&bullets["$defs"]["entry"]["properties"]);
        let mut want: Vec<String> = ENGINE_BULLET_KEYS.iter().map(|s| s.to_string()).chain(["extends", "set", "unset"].map(String::from)).collect();
        want.sort();
        assert!(engine == want && retail.contains(&"lifetime".to_string()), "the bullet keys marked engine are ENGINE_BULLET_KEYS and the entry merge's: {engine:?}");
        // x-default-from: exactly the table, at the top level and below it
        let mut seen = 0;
        for (path, fill) in SHIP_FILLS {
            let mut parts = path.split('.');
            let node = &ship["properties"][parts.next().unwrap()];
            let node = match parts.next() {
                None => node,
                Some(sub) => &resolve(ship, node)["properties"][sub],
            };
            assert_eq!(node["x-default-from"], fill.name(), "{path}");
            seen += 1;
        }
        fn count(v: &Value) -> usize {
            match v {
                Value::Object(m) => m.iter().map(|(k, v)| usize::from(k == "x-default-from") + count(v)).sum(),
                Value::Array(a) => a.iter().map(count).sum(),
                _ => 0,
            }
        }
        assert_eq!(count(ship), seen, "no annotation outside the table");
        // a gun's derived keys are exactly `GUN_FILLS`; a bullet derives none
        for (key, fill) in crate::data::GUN_FILLS {
            assert_eq!(guns["$defs"]["entry"]["properties"][*key]["x-default-from"], fill.name(), "{key}");
        }
        assert_eq!((count(guns), count(bullets)), (crate::data::GUN_FILLS.len(), 0));
        assert_eq!(guns["$defs"]["entry"]["properties"]["Can Be Fired While Cloaked"]["x-default-from"], "bullet");
        // a key filled from a source does not also say its value is null
        fn null_beside_fill(v: &Value) -> usize {
            match v {
                Value::Object(m) => usize::from(m.contains_key("x-default-from") && m.get("default").is_some_and(Value::is_null)) + m.values().map(null_beside_fill).sum::<usize>(),
                Value::Array(a) => a.iter().map(null_beside_fill).sum(),
                _ => 0,
            }
        }
        assert_eq!([ship, guns, bullets].map(null_beside_fill), [0, 0, 0], "a null default beside x-default-from");
        assert_eq!(ship["properties"]["engines"]["x-default-from"], "model");
        assert_eq!(ship["properties"]["crew_posts"]["x-default-from"], "race_and_size");
        assert_eq!(ship["properties"]["tow"]["x-default-from"], "hull");
        assert_eq!(ship["properties"]["cloakable"]["x-default-from"], "ship_id");
        assert_eq!(resolve(ship, &ship["properties"]["guns"])["properties"]["bank"]["x-default-from"], "weapon_panel");
    }

    fn has_required(node: &Value) -> bool {
        match node {
            Value::Object(map) => map.iter().any(|(k, v)| k == "required" && v.is_array()) || map.values().any(has_required),
            Value::Array(items) => items.iter().any(has_required),
            _ => false,
        }
    }

    #[test]
    fn no_published_schema_requires_a_key_so_partial_mod_files_validate() {
        for (name, schema) in schemas() {
            assert!(!has_required(&schema), "{name} still has a `required` list");
        }
        // The loader's own types do list them (the strip is the published view only), and the keys are still described.
        assert!(has_required(&crate::data::schemas()[0].1), "the loader's schema still knows what a complete file has");
        let all = schemas();
        let ship = &all[0].1;
        assert!(ship["properties"]["sections"]["additionalProperties"].is_object() || ship["properties"]["sections"].is_object());
        // A minimal extending file: nothing is demanded, both keys are described.
        let mini = json!({"extends": "Ship_X", "points": 100});
        assert!(unknown(ship, &mini).is_empty(), "{:?}", unknown(ship, &mini));
        assert_eq!(ship["properties"]["points"]["type"], "integer");
    }

    fn remove_path(v: &mut Value, path: &str) {
        let mut parts: Vec<&str> = path.split('.').collect();
        let last = parts.pop().unwrap();
        let mut at = v;
        for p in parts {
            at = &mut at[p];
        }
        at.as_object_mut().unwrap().remove(last);
    }

    #[test]
    fn x_required_new_of_guns_and_bullets_is_what_the_loader_needs() {
        let all = schemas();
        let full_gun = json!({"Mount Type": "Medium Mount", "Victory Point Cost": 3, "MuzzleFlashEffect": "Fx", "SoundName": "s", "SoundVolume": 1, "Is Lobbing Gun": false,
            "MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 1, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "BulletTypeName_Primary": "B", "visual": {"base": "a", "barrel": "b", "pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1,
            "VerticalMinAngle": 0, "VerticalMaxAngle": 1, "beam": {"charge": 1}});
        let full_bullet = json!({"lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {"Wood": ["a"]}, "damage": {"Wood": [1, 2, 0, 0, 0]}, "hit_fx": "H", "decal": "Small", "hitpoints": 2});
        for (name, entry, full) in [("guns.schema.json", &all[1].1, full_gun), ("bullets.schema.json", &all[2].1, full_bullet)] {
            let is_gun = name.starts_with("guns");
            let load = |v: &Value| if is_gun { crate::data::gun_from_value("G", v.clone()).map(|_| ()) } else { crate::data::bullet_from_value("B", v.clone()).map(|_| ()) };
            let required = required_new(if is_gun { "data/weapons/guns.json" } else { "data/weapons/bullets.json" });
            assert_eq!(entry["$defs"]["entry"]["x-required-new"], json!(required));
            // the loader's own (unstripped) types say the same
            let mut own = vec![];
            required_paths(&crate::data::schemas()[if is_gun { 1 } else { 2 }].1, &crate::data::schemas()[if is_gun { 1 } else { 2 }].1["$defs"]["entry"], "", &mut own);
            assert_eq!(own, required);
            assert!(required.len() >= 5, "{name}: {required:?}");
            assert_eq!(load(&full), Ok(()), "{name}: the full entry loads");
            // with only the required fields, it loads; without any one of them, it does not
            let mut least = full.clone();
            let optional: Vec<String> = {
                let mut all_paths = vec![];
                for (k, v) in full.as_object().unwrap() {
                    all_paths.push(k.clone());
                    if let Some(o) = v.as_object().filter(|_| k == "visual") {
                        all_paths.extend(o.keys().map(|n| format!("{k}.{n}")));
                    }
                }
                all_paths.into_iter().filter(|p| !required.contains(p)).collect()
            };
            for p in &optional {
                if !p.contains('.') {
                    remove_path(&mut least, p);
                }
            }
            assert_eq!(load(&least), Ok(()), "{name}: the required fields alone load ({required:?})");
            for p in &optional {
                let mut one = full.clone();
                remove_path(&mut one, p);
                assert_eq!(load(&one), Ok(()), "{name}: `{p}` is optional");
            }
            for p in &required {
                let mut one = full.clone();
                assert!(full.pointer(&format!("/{}", p.replace('.', "/"))).is_some(), "{name}: the fixture lacks required `{p}`");
                remove_path(&mut one, p);
                assert!(load(&one).is_err(), "{name}: `{p}` is listed required but the loader does without it");
            }
        }
    }

    #[test]
    fn a_representative_file_of_each_kind_uses_only_keys_the_schema_knows() {
        let all = schemas();
        let ship = json!({
            "$schema": "ship.schema.json", "race": "Test", "skirmish": true, "core_hp": 60, "points": 10, "fuel": false,
            "physics": {"Mass": 100, "MaxThrust": 10, "MaxSpeed": 5, "RotationalFriction": 1, "MaxAngularAcceleration": 1, "MinExtents": [0, 0, 0]},
            "sections": {"Hull": {"layer": "Hull", "material": "Wood", "hp": 10, "core_pct": 0.5, "vital_ship": true, "vital_speed": false, "vital_turn": false,
                                  "destruct": {"fx": "X", "start": 1, "end": 2, "point": [0, 0, 0]}, "debris": {"model": "m", "pivot": [0, 0, 0]}}},
            "guns": {"Gun_A": {"pos": [0, 1, 2], "rot": [0, 0, 0], "arc_deg": 90, "gun": "Gun", "bank": "Bank1"}},
            "engines": [{"label": "E", "pos": [0, 0, 0], "rot": [0, 0, 0], "fx": "F"}], "wakes": [{"pos": [0, 0, 0], "fx": "W"}], "flags": [{"label": "Flag_Top", "pos": [0, 0, 0]}],
            "crew_posts": {"Gunners": 2}, "sphere": {"center": [0, 0, 0], "radius": 3},
            "crew_nodes": [{"name": "Crew_Walk_P_0", "pos": [0, 0, 0], "rot": [0, 0, 0]}],
            "tow": {"tower": [0, 1, 2], "towee": [0, -1, 2]}, "homing": [0, 0, 1]
        });
        let gun = json!({"$schema": "x", "Gun": {"MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 1, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "BulletTypeName_Primary": "B", "visual": {"base": "a", "pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1,
            "VerticalMinAngle": 0, "VerticalMaxAngle": 1, "Mount Type": "Medium Mount", "beam": {"charge": 1}}});
        let bullet = json!({"B": {"lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {"Wood": ["a"]}, "damage": {"Wood": [1, 2, 0, 0, 0]}, "hit_fx": "H", "physics": {"Mass": 1}}});
        let crew = json!({"$schema": "x", "Town": [{"name": "Crew_Walk_A_0", "pos": [0, 0, 0]}]});
        let modjson = json!({"$schema": "mod.schema.json", "id": "m", "name": "M", "version": "1", "description": "d", "category": "Ships", "missions": ["a"], "default": true,
            "format": 1, "game_version": "0.2.0", "requires": ["other"]});
        for ((name, schema), doc) in all.iter().zip([ship, gun, bullet, crew, modjson]) {
            let unknown = unknown(schema, &doc);
            assert!(unknown.is_empty(), "{name}: keys the schema does not know: {unknown:?}");
        }
        // The checker itself notices a typo.
        assert_eq!(unknown(&all[0].1, &json!({"sigth": 1, "tow": {"tower": [0, 0, 0], "tow": 1}})), ["sigth", "tow.tow"]);
        // ... and offers what it knows there, so a tool can suggest the nearest key
        let typo = unknown_keys(&all[0].1, &json!({"sigth": 1}));
        assert!(typo[0].1.iter().any(|k| k == "sight"), "{typo:?}");
    }

    #[test]
    fn a_wake_entry_with_the_retail_label_and_rot_has_no_unknown_key() {
        let all = schemas();
        let wake = json!({"wakes": [{"label": "Wake_0", "pos": [0, 1, 0], "rot": [0, 0, 0], "fx": "wake"}]});
        assert!(unknown_keys(&all[0].1, &wake).is_empty(), "{:?}", unknown_keys(&all[0].1, &wake));
        let typo = json!({"wakes": [{"pos": [0, 1, 0], "fx": "wake", "lable": "x"}]});
        assert_eq!(unknown_keys(&all[0].1, &typo)[0].0, "wakes[0].lable");
    }

    #[test]
    fn the_schema_key_is_ignored_by_the_loaders_of_the_whole_file_types() {
        let dir = scratch("schemakey");
        std::fs::create_dir_all(dir.join("data/weapons")).unwrap();
        std::fs::write(dir.join("data/weapons/guns.json"), r#"{"$schema": "x"}"#).unwrap();
        std::fs::write(dir.join("data/weapons/bullets.json"), r#"{"$schema": "x"}"#).unwrap();
        std::fs::write(dir.join("data/crew_nodes.json"), r#"{"$schema": "x", "Town": [{"name": "Crew_Walk_A_0", "pos": [0, 0, 0]}]}"#).unwrap();
        let (guns, bullets) = crate::data::load_weapons(&dir);
        assert!(guns.is_empty() && bullets.is_empty());
        assert_eq!(crate::data::crew_nodes::load_scenery(&dir).len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn check_mission_finds_an_unknown_volume() {
        let mission = json!({
            "players": ["Hero"],
            "volumes": {"Gate Area": [[0, 0], [10, 0], [10, 10]]},
            "rules": [{"name": "R", "Run Once": true, "conditions": [{"Type": "Enter Volume", "Group Name": "Hero", "Volume Name": "Gate Aera"}],
                       "actions": [{"Type": "NIS Start"}]}]
        });
        let problems = check_mission(&mission, &Value::Null, &Value::Null, false);
        assert!(problems.iter().any(|p| p.level == Level::Error && p.field == "Volume Name" && p.message.contains("unknown volume 'Gate Aera'")), "{problems:#?}");
        assert!(crate::rules::check::known_names(&mission).contains("Hero"));
    }

    #[test]
    fn axes_and_rotations_round_trip_as_the_loader_reads_them() {
        for p in [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [-4.5, 10.25, -0.5]] {
            assert_eq!(bevy_to_game(game_to_bevy(p)), p);
            assert_eq!(game_to_bevy(p), crate::data::conv(p[0] as f32, p[1] as f32, p[2] as f32));
        }
        // forward in the files is Bevy -z
        assert_eq!(game_to_bevy([0.0, 1.0, 0.0]), bevy::math::Vec3::NEG_Z);
        assert_eq!(crew_kind("Crew_Walk_P_0"), Some("Walk"));
        assert_eq!(crew_kind("Crew_Climb_Main_a"), Some("Climb"));
        assert_eq!(crew_kind("Crew_Race_Pirate"), Some("Race"));
        assert_eq!(crew_kind("Crew_Dance_1"), None);
        assert_eq!(crew_kind("Gun_Mount"), None);
    }

    #[test]
    fn what_tools_need_is_reachable_from_here() {
        // The editor uses these through `authoring` only (#931): a removed re-export breaks this test, not only the editor's build.
        let _: (u32, &str, &str, [&str; 3]) = (MOD_FORMAT, ONLY_MOD, DEFAULT_SHIP, Equivalence::NAMES);
        let _: fn(&str) -> Option<[u64; 3]> = parse_version;
        let _: fn(Option<&Path>) -> Vec<Installed> = installed;
        let _: fn(&Path, Option<&Path>) -> Vec<Installed> = installed_in;
        let _: fn() -> Option<PathBuf> = user_dir;
        let _: fn(&mut Vec<Value>, &Value, Option<&str>) -> i64 = human_ship;
        let _: fn(&Path, &str) -> Imported = imported;
        let _: fn(&[u8]) -> Option<Facts> = read_model;
        let facts: Option<Facts> = read_model(b"not a model");
        assert!(facts.is_none());
        let _: Option<(&Layer, &Point)> = None;
    }

    #[test]
    fn retail_ids_mod_folders_and_the_bundled_mods_of_a_binary() {
        assert!(is_retail_mission("mission01") && is_retail_mission("mission13") && is_retail_mission("tutorial") && is_retail_mission("basic_tutorial"));
        assert!(!is_retail_mission("mission1") && !is_retail_mission("my_mission") && !is_retail_mission("missionAB"));
        // content/ is laid over the import like a mod: its folders are mod folders (templates are compiled in, `templates`)
        let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content");
        for e in std::fs::read_dir(content).unwrap().flatten().filter(|e| e.path().is_dir()) {
            let name = e.file_name().into_string().unwrap();
            assert!(name == "templates" || MOD_FOLDERS.contains(&name.as_str()), "{name}");
        }
        let d = std::env::temp_dir().join(format!("procyon-bundled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (release, checkout) = (d.join("release"), d.join("checkout"));
        for dir in [release.join("mods"), checkout.join("mods"), checkout.join("game/target/debug"), checkout.join("content")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(checkout.join("game/Cargo.toml"), "").unwrap();
        assert_eq!(bundled_mods_dir_for(Some(&release.join("openprocyon")), Some(&checkout)), Some(release.join("mods")), "beside the binary first");
        let built = checkout.join("game/target/debug/openprocyon");
        assert_eq!(bundled_mods_dir_for(Some(&built), None), Some(checkout.join("mods")), "else the checkout above the binary");
        assert_eq!(bundled_mods_dir_for(Some(&d.join("elsewhere/openprocyon")), Some(&checkout.join("game"))), Some(checkout.join("mods")), "or above the working folder");
        assert_eq!(bundled_mods_dir_for(Some(Path::new("openprocyon")), Some(&release)), Some(release.join("mods")), "a relative binary is in the working folder");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_models_crew_nodes_are_points_of_their_own_kind() {
        use crate::data::derive;
        let node = |name: &str| serde_json::json!({"name": name, "translation": [1.0, 2.0, 3.0]});
        // `point_kind` on single nodes: a crew name wins over the name guesses; an explicit kind wins over both
        assert_eq!(derive::point_kind(&node("Crew_Work_Engine"), "Crew_Work_Engine").as_deref(), Some(derive::CREW_NODE));
        assert_eq!(derive::point_kind(&node("Crew_Gun_Mount_1"), "Crew_Gun_Mount_1").as_deref(), Some(derive::CREW_NODE));
        assert_eq!(derive::point_kind(&node("Engine_1"), "Engine_1").as_deref(), Some("EnginePortPlacement"));
        let tagged = serde_json::json!({"name": "Crew_Walk_A_0", "extras": {"kind": "WakePlacement"}});
        assert_eq!(derive::point_kind(&tagged, "Crew_Walk_A_0").as_deref(), Some("WakePlacement"));
        assert_eq!(derive::point_kind(&node("Crew_Dance_1"), "Crew_Dance_1"), None, "not a crew kind");
    }
}
