//! Ship, gun and bullet definitions loaded from `assets/data` (format: docs/data-format.md).
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

mod asteroids;
mod crew;
pub mod crew_nodes;
pub mod lamps;
pub mod maps;
pub mod mission_doc;
pub mod scenery_docs;
mod ships;
mod weapons;
pub use crew::{CrewMember, roster};
pub use maps::{MapDoc, shape_problems};
pub use mission_doc::{MediaDoc, MissionDoc};
pub use ships::{
    CREW_POSTS, Fill, SHIP_FILLS, SHIP_REQUIRED_NEW, bank_number, bank_well_formed, derive, effective_banks, fill_of, load_class, resolved, try_load_class,
    try_load_class_without_weapons,
};
pub(crate) use ships::{hit_layers, mount_rotation, ship_models};
pub(crate) use weapons::lenient;
pub use weapons::{
    BULLET_KEYS, BULLETS, ENTRY_EXTENDS, GUN_FILLS, GUNS, GunMount, bullet_from_entry, bullet_from_value, default_display_name, default_icon, default_lob_art, extend_entries,
    gun_from_entry, gun_from_value, gun_mount, is_fixed_mount, link_bullets, mount_class, normal_mount_type, resolve_entries, rule_names, try_load_weapons,
};

/// The JSON schemas of the files a modder writes, by file name (`ship.schema.json`, ...): `ship.json`, `guns.json`, `bullets.json`,
/// `data/crew_nodes.json`, `data/lights.json`. `authoring::schemas` adds `mod.json` and `map.json` (`map_schema`).
pub fn schemas() -> Vec<(&'static str, Value)> {
    vec![
        ("ship.schema.json", ships::schema()),
        ("guns.schema.json", weapons::guns_schema()),
        ("bullets.schema.json", weapons::bullets_schema()),
        ("crew_nodes.schema.json", crew_nodes::schema()),
        ("lights.schema.json", lamps::schema()),
    ]
}

/// The JSON schema of `maps/<id>/map.json` (`map.schema.json`), generated from [`MapDoc`].
pub fn map_schema() -> Value {
    maps::schema()
}

/// The file as errors name it: its path in the asset root and its source, which for a file a mod provided is the mod's own file even
/// when the overlay holds a merged copy (`modding::origin_of`).
pub(crate) fn asset_context(path: &std::path::Path) -> String {
    let source = crate::modding::origin_of(path).map(|(_, file)| file).or_else(|| std::fs::canonicalize(path).ok()).unwrap_or_else(|| path.to_path_buf());
    format!("{} (source {})", path.display(), source.display())
}

/// Why a data file could not be loaded: the file, the mod folder that provided it (when it came from one) and the underlying
/// message (serde's carries the line, column and, for typed reads, the field).
#[derive(Debug)]
pub enum DataError {
    Read { path: std::path::PathBuf, source_mod: Option<String>, error: std::io::Error },
    Parse { path: std::path::PathBuf, source_mod: Option<String>, error: serde_json::Error },
}

impl DataError {
    pub fn path(&self) -> &std::path::Path {
        match self {
            DataError::Read { path, .. } | DataError::Parse { path, .. } => path,
        }
    }
    /// The mod folder the file came from, if it came from one.
    pub fn source_mod(&self) -> Option<&str> {
        match self {
            DataError::Read { source_mod, .. } | DataError::Parse { source_mod, .. } => source_mod.as_deref(),
        }
    }
}

impl std::fmt::Display for DataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let from = self.source_mod().map(|m| format!(" from mod {m:?}")).unwrap_or_default();
        match self {
            DataError::Read { path, error, .. } => write!(f, "{}{from}: {error}; run tools/build_assets.sh if assets are missing", asset_context(path)),
            DataError::Parse { path, error, .. } => write!(f, "{}{from}: {error}", asset_context(path)),
        }
    }
}

impl std::error::Error for DataError {}

/// The folder name of the active mod that provides `path` (a link into the overlay is followed to its source).
pub(crate) fn mod_of(path: &std::path::Path) -> Option<String> {
    if let Some((dir, _)) = crate::modding::origin_of(path) {
        return Some(dir.file_name()?.to_string_lossy().into_owned());
    }
    let source = std::fs::canonicalize(path).ok()?;
    crate::modding::active().iter().find(|m| std::fs::canonicalize(m).is_ok_and(|m| source.starts_with(m))).and_then(|m| Some(m.file_name()?.to_string_lossy().into_owned()))
}

/// Typed read of a JSON file, naming `source_mod` as the provider in errors (`None`: found out from the active mods).
pub fn load_as<T: serde::de::DeserializeOwned>(path: &std::path::Path, source_mod: Option<&str>) -> Result<T, DataError> {
    let source_mod = source_mod.map(String::from).or_else(|| mod_of(path));
    let bytes = std::fs::read(path).map_err(|error| DataError::Read { path: path.to_path_buf(), source_mod: source_mod.clone(), error })?;
    serde_json::from_slice(&bytes).map_err(|error| DataError::Parse { path: path.to_path_buf(), source_mod, error })
}

/// The one typed load path: a JSON file as `T`, or a `DataError` naming the file, its mod and serde's field/line/column message.
/// Unknown fields stay allowed unless `T` denies them.
pub fn load<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, DataError> {
    load_as(path, None)
}

/// A data file a feature can live without, read through `load`. Absent: `None`, quietly. Present but unreadable or not a `T`: one
/// `error:` line naming the file, its mod and serde's field/line/column message, then the same file of the base assets (`base`,
/// the retail import) when there is one and it reads; else `None`, and `instead` says what the game does without it. Never a panic.
pub fn load_or_base<T: serde::de::DeserializeOwned>(path: &std::path::Path, base: Option<&std::path::Path>, instead: &str) -> Option<T> {
    if !path.is_file() {
        return None;
    }
    let error = match load::<T>(path) {
        Ok(v) => return Some(v),
        Err(e) => e,
    };
    let same = |b: &std::path::Path| std::fs::canonicalize(b).ok() == std::fs::canonicalize(path).ok();
    match base.filter(|b| b.is_file() && !same(b)).map(load::<T>) {
        Some(Ok(v)) => {
            eprintln!("error: {error}; using the base file");
            Some(v)
        }
        Some(Err(base_error)) => {
            eprintln!("error: {error}; the base file fails too ({base_error}); {instead}");
            None
        }
        None => {
            eprintln!("error: {error}; {instead}");
            None
        }
    }
}

/// `load_or_base` for `rel` under the asset root, with the same file of the base assets as the fallback.
pub fn load_asset<T: serde::de::DeserializeOwned>(rel: &str, instead: &str) -> Option<T> {
    load_or_base(&crate::assets_dir().join(rel), Some(&crate::base_assets().join(rel)), instead)
}

/// Typed required asset with the resolved source path and serde's field/line/column diagnostic.
fn read_typed<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T, String> {
    load(path).map_err(|e| e.to_string())
}

/// The names the game looks sounds and models up by, found by scanning an asset root (the game's overlay, or a mod/base folder for
/// `--check-mod`). One scan code for the runtime lookups (`audio::sound`, `model`) and the authoring checks.
#[derive(Default)]
pub struct AssetIndex {
    /// Lower-case file stem of every `.ogg` under `sound/` and `maps/*/speech/` -> its path relative to the root.
    pub sounds: HashMap<String, String>,
    /// File name of every model under `models/` -> its path relative to the root.
    pub models: HashMap<String, String>,
}

impl AssetIndex {
    /// Sounds and models of `root`.
    pub fn scan(root: &std::path::Path) -> AssetIndex {
        AssetIndex { sounds: Self::scan_sounds(root), models: Self::scan_models(root) }
    }
    /// Sounds only: `sound/<kind>/` and each mission's `maps/<id>/speech/`, so mods may add sounds anywhere under those folders.
    pub fn scan_sounds(root: &std::path::Path) -> HashMap<String, String> {
        let mut files = vec![];
        crate::modding::walk(&root.join("sound"), std::path::Path::new("sound"), &mut files);
        for m in std::fs::read_dir(root.join("maps")).into_iter().flatten().flatten() {
            let id = m.file_name();
            crate::modding::walk(&m.path().join("speech"), &std::path::Path::new("maps").join(&id).join("speech"), &mut files);
        }
        files
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e == "ogg"))
            .filter_map(|p| Some((p.file_stem()?.to_str()?.to_lowercase(), p.to_string_lossy().replace('\\', "/"))))
            .collect()
    }
    /// Models only: GLBs live in `models/<category>/` (tools/models.py), mods may add models anywhere under `models/`.
    pub fn scan_models(root: &std::path::Path) -> HashMap<String, String> {
        let mut files = vec![];
        crate::modding::walk(&root.join("models"), std::path::Path::new("models"), &mut files);
        files.iter().filter_map(|p| Some((p.file_name()?.to_str()?.to_string(), p.to_string_lossy().replace('\\', "/")))).collect()
    }
}

/// Whether the model at `path` (below the asset root, `/`-separated, as [`AssetIndex::scan_models`] gives it) can be the model of a
/// scenery type of its own: what a map object's `scene` draws. The spawner draws any model there, so this leaves out only the models
/// the battle draws as something else: the skies (`models/sky/`, a map's `sky`), the HUD markers (`models/ui/`), the guns
/// (`models/weapons/`, on a ship's mounts), the pieces that break off a ship or base (`models/debris/`, or `Broken` in the file name:
/// `BaseProcyonsBrokenDB01`; `combat::damage`), and a part of a gun, shell or effect (`_Layer` in the file name: `gun_*_Layer2`,
/// `HeavyCarronadeBullet_Layer1`, `Periscope_Layer1`). Everything else qualifies: the islands, rocks, volcanoes, bases and wrecks the
/// retail maps place, the animals, and a mod's model in a folder of its own (unless its file name has `_Layer` or `Broken` in it: the
/// name parts count in every folder). PROVISIONAL: the folders and name parts are the importer's
/// categories (`tools/models.py`); the original has no such list (#1042).
pub fn scenery_model(path: &str) -> bool {
    let (folder, file) = (path.strip_prefix("models/").unwrap_or(path), path.rsplit('/').next().unwrap_or(path));
    let other = ["sky/", "ui/", "weapons/", "debris/"].iter().any(|f| folder.starts_with(f));
    path.ends_with(".glb") && !other && !["_Layer", "Broken"].iter().any(|w| file.contains(w))
}

/// Asset path of a converted model given its file name (`NavyCutterShip.glb`): found through [`AssetIndex`], scanned once.
/// Unknown names fall back to the asset root.
pub fn model(file: &str) -> String {
    static INDEX: OnceLock<HashMap<String, String>> = OnceLock::new();
    let index = INDEX.get_or_init(|| AssetIndex::scan_models(crate::assets_dir()));
    index.get(file).cloned().unwrap_or_else(|| file.to_string())
}

/// The scene of a converted model (`model(file)`), ready to spawn.
pub fn scene(assets: &AssetServer, file: &str) -> WorldAssetRoot {
    WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(model(file))))
}

/// Converted single-material mesh geometry; malformed or unsupported GLBs fail without indexing outside buffers.
pub fn mesh_geometry(root: &std::path::Path, name: &str) -> Option<(Vec<Vec3>, Vec<[f32; 2]>, Vec<u32>)> {
    let bytes = std::fs::read(root.join(model(&format!("{name}.glb")))).ok()?;
    let (doc, end) = glb_json(&bytes)?;
    let start = end.checked_add(8)?;
    let length = u32::from_le_bytes(bytes.get(end..end.checked_add(4)?)?.try_into().ok()?) as usize;
    if bytes.get(end.checked_add(4)?..start)? != b"BIN\0" {
        return None;
    }
    let bin = bytes.get(start..start.checked_add(length)?)?;
    let prims = doc["meshes"][0]["primitives"].as_array()?;
    if prims.len() != 1 {
        return None;
    }
    let acc = |index: u64, width: usize| -> Option<(&[u8], u64)> {
        let a = &doc["accessors"][index as usize];
        let view = &doc["bufferViews"][a["bufferView"].as_u64()? as usize];
        let local = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let offset = (view["byteOffset"].as_u64().unwrap_or(0) as usize).checked_add(local)?;
        let length = (a["count"].as_u64()? as usize).checked_mul(width)?;
        if view["buffer"].as_u64().unwrap_or(0) != 0
            || view["byteStride"].as_u64().is_some_and(|stride| stride != width as u64)
            || local.checked_add(length)? > view["byteLength"].as_u64()? as usize
        {
            return None;
        }
        Some((bin.get(offset..offset.checked_add(length)?)?, a["componentType"].as_u64()?))
    };
    let p = &prims[0];
    let (positions, pt) = acc(p["attributes"]["POSITION"].as_u64()?, 12)?;
    let (uvs, ut) = acc(p["attributes"]["TEXCOORD_0"].as_u64()?, 8)?;
    let index = p["indices"].as_u64()?;
    let it = doc["accessors"][index as usize]["componentType"].as_u64()?;
    if pt != 5126 || ut != 5126 || ![5123, 5125].contains(&it) {
        return None;
    }
    let (indices, _) = acc(index, if it == 5123 { 2 } else { 4 })?;
    let f = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
    let pos: Vec<_> = positions.as_chunks::<12>().0.iter().map(|b| Vec3::new(f(&b[0..4]), f(&b[4..8]), f(&b[8..12]))).collect();
    let uv: Vec<_> = uvs.as_chunks::<8>().0.iter().map(|b| [f(&b[0..4]), f(&b[4..8])]).collect();
    let idx: Vec<_> = indices
        .chunks_exact(if it == 5123 { 2 } else { 4 })
        .map(|b| if it == 5123 { u16::from_le_bytes(b.try_into().unwrap()) as u32 } else { u32::from_le_bytes(b.try_into().unwrap()) })
        .collect();
    (pos.len() == uv.len() && pos.iter().all(|p| p.is_finite()) && uv.iter().flatten().all(|v| v.is_finite()) && idx.iter().all(|i| (*i as usize) < pos.len()))
        .then_some((pos, uv, idx))
}

/// The JSON chunk of a binary glTF 2.0 file and the offset where it ends (the BIN chunk header follows); None unless the header is valid.
pub(crate) fn glb_json(bytes: &[u8]) -> Option<(Value, usize)> {
    if bytes.get(0..4)? != b"glTF" || bytes.get(4..8)? != 2u32.to_le_bytes() || bytes.get(16..20)? != b"JSON" {
        return None;
    }
    let size = u32::from_le_bytes(bytes.get(12..16)?.try_into().ok()?) as usize;
    let end = 20usize.checked_add(size)?;
    Some((serde_json::from_slice(bytes.get(20..end)?).ok()?, end))
}

#[derive(Debug, PartialEq)]
pub struct AsteroidDef {
    pub scene: String,
    pub hp: f32,
    pub mass: f32,
    pub radius: f32,
    /// Metres per second per second: the push a belt rock's controller applies (the object definition's `Acceleration`).
    pub acceleration: f32,
    pub children: Vec<String>,
    pub effect: String,
}
#[derive(Resource)]
pub struct AsteroidDefs(pub HashMap<String, AsteroidDef>);
impl FromWorld for AsteroidDefs {
    /// Required data: a missing or invalid file stops the game with the error naming the file, its mod and the entry and field.
    fn from_world(_: &mut World) -> Self {
        Self(asteroids::try_load(&crate::assets_dir().join("data/asteroids.json")).unwrap_or_else(|e| panic!("{e}")))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GunDef {
    pub mount_type: Option<String>,
    pub points: Option<u32>,
    pub exclusion: Option<String>,
    pub point_defense: bool,    // WOT `Is PointDefense Gun`: automatic anti-torpedo/mine gun, never fires at ships
    pub torpedo_launcher: bool, // WOT `Is TorpedoLauncher Gun`: the only guns whose reload the gunner shortens (docs/re/gunnery.md)
    pub muzzle: f32,
    pub reload: f32,
    pub burst: u32,
    pub burst_reload: f32,
    /// WOT `CalculateAccuracyDeviationDuringBurst`: the deviation angle is drawn for every shot, not once per burst.
    pub dev_per_shot: bool,
    pub range: [f32; 3], // effective, long, maximum
    /// Per range band (effective, long, maximum): the ricochet factor a shell of this gun takes when fired (0 when absent).
    pub ricochet: [f32; 3],
    pub deviation: [f32; 3], // per range band (effective, long, maximum): accuracy deviation (rad); PROVISIONAL: used as max cone half-angle
    pub gravity: bool,
    pub bullet: String,
    /// The second bullet (`BulletTypeName_Secondary`): a harpoon gun's grappling harpoon.
    pub secondary: Option<String>,
    /// `bullet` is a torpedo (`BulletDef::torpedo`): its shells launch level and lead their target, and the crew calls "torpedoes
    /// away". Read from the bullet table at load (`try_load_weapons`); false for a gun read on its own (`gun_from_value`).
    pub bullet_torpedo: bool,
    /// `bullet` is a mine (`BulletDef::mine`): the crew says nothing when it fires. Read like `bullet_torpedo`.
    pub bullet_mine: bool,
    /// Indirect: the player arms its bank and clicks the sea to fire it, an island tower lobs it. `Is Lobbing Gun`, or for a gun
    /// without the key its name (or its root's, an `extends` variant's) is a mortar, mine or gravity charge (PROVISIONAL name rule);
    /// and any gun whose bullet lays mines (`link_bullets`).
    pub indirect: bool,
    /// A harpoon gun, which grapples: it has a `BulletTypeName_Secondary` (the grappling harpoon), or for a gun without the key its
    /// name (or its root's) says Harpoon (PROVISIONAL name rule).
    pub grapple: bool,
    /// Not retail: the HUD and Arms-screen icon, a `hud.hdt` sprite name (key `icon`; default from the gun's name, an `extends`
    /// child's from its parent).
    pub icon: String,
    /// Not retail: the name the Arms screen shows (key `display_name`; default the gun's name without `Gun_`, `_` read as spaces).
    pub display_name: String,
    /// Not retail: the armed bank's cursor over the sea, with and without a firing solution (key `lob_cursor`, two `hud.hdt` sprite
    /// names). Default from the gun's bullet (`try_load_weapons`): the retail cursors of a gravity charge, a Nova mortar or a blast;
    /// for a bullet with none of these payloads, its name's (`BulletDef::lob_art`); None otherwise (no lob cursor is drawn).
    pub lob_cursor: Option<[String; 2]>,
    /// Not retail: the armed bank's marker on the sea, with and without a firing solution (key `lob_marker`, two model names).
    /// Default like `lob_cursor`.
    pub lob_marker: Option<[String; 2]>,
    pub base: Option<String>,   // glb of the turning base
    pub barrel: Option<String>, // glb of the pitching barrel
    pub pivot: Vec3,            // barrel pivot in the base frame
    pub muzzles: Vec<Vec3>,     // muzzle points in the base frame, like the barrel mesh (see `combat::spawn_gun`)
    /// Turret base turn rate (rad/s, WOT HorizontalRotationSpeed).
    pub yaw_speed: f32,
    /// Barrel elevation rate (rad/s, WOT VerticalRotationSpeed).
    pub pitch_speed: f32,
    /// Barrel elevation limits (rad, WOT VerticalMin/MaxAngle).
    pub pitch_limits: [f32; 2],
    pub muzzle_fx: Option<String>,
    pub sound: Option<(String, f32, f32)>, // fire sound: name, volume, max distance
    /// WOT 'Is Lobbing Gun' with its 'LobAngle' (rad): mortars and gravity charges fire on this fixed high arc.
    pub lob: Option<f32>,
    /// WOT 'Can Be Fired While Cloaked' (torpedoes and gatlings).
    pub cloak_fire: bool,
    /// Not retail: a mod gun with a `beam` block charges, then holds a beam instead of firing shells (`combat/beam.rs`).
    pub beam: Option<BeamDef>,
}

/// Not retail: the `ship.json` keys the engine adds (no retail counterpart; `docs/data-format.md` "ship.json keys", Source
/// `engine`). Every other key the ship loader reads carries a retail value. `tests/test_extensions.py` keeps this list, the loader
/// and the docs in step.
pub const ENGINE_SHIP_KEYS: &[&str] = &["extends", "model", "geometry", "fuel", "crew_nodes", "lights", "tow", "homing", "boarding", "kind", "takes_owner", "armed"];
/// Not retail: the gun keys of `guns.json` the engine adds (`beam`, a beam gun; `icon`, `display_name`, `lob_cursor`, `lob_marker`,
/// whose defaults come from the gun's name and its bullet, #257). Checked like `ENGINE_SHIP_KEYS`.
pub const ENGINE_GUN_KEYS: &[&str] = &["beam", "icon", "display_name", "lob_cursor", "lob_marker"];
/// Not retail: the bullet keys of `bullets.json` the engine adds (`cluster`, a bullet that splits in flight; `detonate`, a shell the
/// player may set off early; `gravity`, a gravity well besides any other payload; `repair`, a shell that heals friendly ships; #257).
pub const ENGINE_BULLET_KEYS: &[&str] = &["cluster", "detonate", "gravity", "repair"];

/// Not retail: a beam gun's `beam` block in `guns.json` (for mods). The gun's bullet supplies the damage table (one tick's damage)
/// and the impact effect; `SoundName` plays once when the charge starts, so one sound can carry the charge and the beam.
#[derive(Clone, Debug, PartialEq)]
pub struct BeamDef {
    /// Seconds of charging before the beam fires (the gun glows at the muzzle).
    pub charge: f32,
    /// Seconds the beam is held; then the gun reloads for TimeBetweenBursts.
    pub duration: f32,
    /// Seconds between damage ticks while the beam touches a ship.
    pub tick: f32,
    /// Damage multiplier gained per second the beam stays on the same ship (1 + ramp x seconds), capped at `max_power`.
    pub ramp: f32,
    pub max_power: f32,
    /// Look: the beam's width (world units) and colour (linear RGB, may exceed 1 to bloom).
    pub width: f32,
    pub color: [f32; 3],
}

impl BeamDef {
    /// The damage multiplier after the beam has stayed `seconds` on one ship.
    pub fn power(&self, seconds: f32) -> f32 {
        (1.0 + self.ramp * seconds.max(0.0)).min(self.max_power)
    }
}
impl GunDef {
    /// Time from the first shot of a burst to the next burst: TimeBetweenBursts (seconds) runs from the burst's last shot.
    /// Measured on retail gattling bursts (8 shots 0.15 s apart, a new burst every ~4.1 s) and medium cannons (9.0 s).
    pub fn burst_cycle(&self) -> f32 {
        self.reload + self.burst.saturating_sub(1) as f32 * self.burst_reload
    }
    /// The burst cycle with `cut` seconds taken off TimeBetweenBursts by the gunners (never below 0).
    pub fn burst_cycle_cut(&self, cut: f32) -> f32 {
        (self.reload - cut).max(0.0) + self.burst.saturating_sub(1) as f32 * self.burst_reload
    }

    /// Gravity on this gun's shells (units/s^2): MuzzleSpeed^2 / (sqrt(2) * MaximumRange), so a shell fired at 45 degrees
    /// would carry sqrt(2) times the maximum range. Measured on retail shells of seven guns (docs/re/gunnery.md#shell-gravity);
    /// 0 for guns not flagged BulletAffectedByGravity.
    pub fn shell_gravity(&self) -> f32 {
        if self.gravity && self.range[2] > 0.0 { self.muzzle * self.muzzle / (std::f32::consts::SQRT_2 * self.range[2]) } else { 0.0 }
    }
}
/// What a bullet does besides hitting a hull, resolved from its payload keys (`mine`, `blast` with `kind`, `gravity`; the energy net
/// is `BulletDef::net`). In the original a bullet has one, chosen by its WOT custom-info factory (`kind`); every retail bullet has at
/// most one block, so it resolves to one. Not retail: a bullet may carry several (#257 step 5), each acting as it does alone.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Payload {
    /// Star mortar (and the Nova mortar's secondaries, mission 9's dark matter): a blast sphere where it bursts.
    pub blast: Option<BlastDef>,
    /// Gravity charge: a gravity well where it bursts.
    pub grav: Option<GravDef>,
    /// Mine: it drifts toward ships and bursts on contact.
    pub mine: Option<MineDef>,
    /// Nova mortar (`kind` `NovaMortar`): it splits in flight (`BulletDef::cluster`); one that strikes a hull first is spent there
    /// without a direct hit.
    pub nova: bool,
}

impl Payload {
    /// It leaves something where it bursts (`lob::detonate`): a blast sphere or a gravity well.
    pub fn bursts(&self) -> bool {
        self.blast.is_some() || self.grav.is_some()
    }
    /// It has any payload (a plain shell or torpedo has none).
    pub fn any(&self) -> bool {
        self.bursts() || self.mine.is_some() || self.nova
    }
}

/// A blast sphere growing to `radius` over `duration` seconds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BlastDef {
    pub radius: f32,
    pub duration: f32,
}

/// A gravity well of `radius` that pulls everything inside toward its centre for `duration` seconds, with force `magnitude` at its
/// strongest.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GravDef {
    pub radius: f32,
    pub duration: f32,
    pub magnitude: f32,
}

/// A mine: drifts at `speed` toward ships within `sight`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MineDef {
    pub sight: f32,
    pub speed: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct BulletDef {
    pub glb: Option<String>,
    pub physics: Option<Physics>,
    pub lifetime: f32,
    /// WOT bullet HitPoints: how much the projectile absorbs before it is destroyed (torpedo 16, light Lancer bolt 1).
    pub hitpoints: f32,
    pub impact_snd: HashMap<String, Vec<String>>, // material -> pool, one picked at random per hit
    pub impact_vol: f32,
    pub impact_max: f32,
    pub hit_fx: Option<String>,
    pub bullet_fx: Option<String>,
    pub damage: HashMap<String, [f32; 5]>, // material -> [lower, upper, crit chance, fire chance, initial fire strength]
    pub payload: Payload,
    /// Looping flight sound (name, volume, max distance) and per-material ricochet sound.
    pub travel_snd: Option<(String, f32, f32)>,
    pub ricochet_snd: HashMap<String, String>,
    /// 'Decal Damage Size' class of the scar it leaves (0 Small, 1 Medium, 2 Large).
    pub decal: Option<u8>,
    /// Energy net: a hit slows the ship for `duration` seconds, thrust and top speed x (1 - `dissipated`); nets stack.
    pub net: Option<(f32, f32)>,
    /// A torpedo: the bullet has a `physics` block (guided flight), or for a bullet without one its name (or its root's, an `extends`
    /// variant's) starts with `Bullet_Torpedo` (PROVISIONAL name rule). Point defence shoots at it, currents push it, it goes off at
    /// its lifetime's end and its hits are logged.
    pub torpedo: bool,
    /// A mine: its payload is a mine, or for a bullet without a `mine` block its name (or its root's) says Mine (PROVISIONAL name
    /// rule). The crew says nothing when a gun fires it.
    pub mine: bool,
    /// The default lob cursor and marker of a gun that fires it (`default_lob_art` of its payload, else what a gravity charge, Nova
    /// or star mortar name gives); with and without a firing solution each.
    pub lob_art: Option<([String; 2], [String; 2])>,
    /// How it splits in flight, one entry per separation (key `cluster`; without it, a `kind` `NovaMortar` bullet's one retail
    /// separation, [`Separation::nova`], else none). `combat::shells` sets each off once.
    pub cluster: Vec<Separation>,
    /// Not retail: the player may set the shell off early by clicking its bank's icon while it flies (key `detonate`, #257); it bursts
    /// where it is (`combat::fuse`).
    pub detonate: bool,
    /// Not retail: a repair shell (key `repair`, #257 step 5): hit points restored to the struck section of a friendly ship, by the
    /// section's material (`combat::MATERIALS`), `[lower, upper]`; a material it leaves out restores none.
    pub repair: Option<HashMap<String, [f32; 2]>>,
}

impl BulletDef {
    /// The player may set a shell of it off early (`combat::fuse`): it has `detonate`, or a `cluster` entry with `manual`.
    pub fn manual(&self) -> bool {
        self.detonate || self.cluster.iter().any(|s| s.manual)
    }
}

/// One separation of a cluster bullet (`BulletDef::cluster`): where in flight it goes off, the children it spawns and how they fly.
/// The retail Nova mortar's is [`Separation::nova`]; Not retail: every other value (a bullet's `cluster` key, #257).
#[derive(Clone, Debug, PartialEq)]
pub struct Separation {
    /// The children's bullet (a key of `bullets.json`).
    pub bullet: String,
    pub count: u32,
    /// The spread's angle (radians) and pattern (`combat::lob::spread`).
    pub angle: f32,
    pub shape: Spread,
    /// How far from the parent the children appear, each along its own direction.
    pub offset: f32,
    pub at: SplitAt,
    /// The parent flies on after this separation.
    pub keep_parent: bool,
    /// The effect where it separates, and its sound (name, volume, max distance), played once per separation.
    pub effect: Option<String>,
    pub sound: Option<(String, f32, f32)>,
    pub aim: ClusterAim,
    /// The player may set it off early, by clicking the firing bank's icon while the shell flies (`combat::fuse`).
    pub manual: bool,
}

/// The pattern of a separation's children, `angle` apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    /// The first child straight on, then four at the corners of a square `angle` off in yaw and pitch (the Nova mortar's), the next
    /// four at twice the angle, ...
    Square,
    /// Level, evenly from `angle` to one side to `angle` to the other.
    Fan,
    /// The first child straight on, the others evenly round a ring `angle` off.
    Ring,
}

/// When a separation goes off.
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SplitAt {
    /// At the top of the arc: the step the shell starts to fall (the Nova mortar's).
    Apex,
    /// Once the shell has flown this many seconds.
    Time(f32),
    /// Once the shell is within this distance of its aim point (a shell without one, direct fire, never).
    Distance(f32),
}

/// Where a separation's children fly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClusterAim {
    /// On along the parent's path (the Nova mortar's).
    Path,
    /// Straight down, at the parent's speed.
    Down,
    /// In a straight line at the firing ship's target, at the parent's speed and with no gravity.
    Target,
    /// On an arc to the firing ship's target.
    Lob,
}

impl Separation {
    /// The retail Nova mortar's one separation: at the top of its arc into five `Bullet_NovaMortar_Secondary`, one straight on and
    /// four turned 0.1 rad either way in yaw and pitch, on along its path, with a flash and the detonation sound. PROVISIONAL: the
    /// pattern is not rolled with the shell's spin.
    pub fn nova() -> Self {
        Separation {
            bullet: "Bullet_NovaMortar_Secondary".into(),
            count: 5,
            angle: 0.1,
            shape: Spread::Square,
            offset: 0.0,
            at: SplitAt::Apex,
            keep_parent: false,
            effect: Some(SEPARATION_EFFECT.into()),
            sound: Some((SEPARATION_SOUND.0.into(), SEPARATION_SOUND.1, SEPARATION_SOUND.2)),
            aim: ClusterAim::Path,
            manual: false,
        }
    }
}

/// The original's separation effect and sound (the Nova mortar's): the defaults of a `cluster` entry's `effect` and `sound`.
pub const SEPARATION_EFFECT: &str = "Lancer_Muzzle_Flash";
pub const SEPARATION_SOUND: (&str, f32, f32) = ("Weapon_Novamortar_Detonate", 1.0, 900.0);
#[derive(Clone)]
pub struct Mount {
    pub pos: Vec3,
    pub rot: Quat, // mount orientation in the ship frame (yaw, pitch, roll; inverted mounts are pitched 180 degrees)
    pub arc: f32,  // radians; PROVISIONAL: WOT placement angle is interpreted as the total horizontal arc
    pub gun: String,
    pub bank: usize,           // weapon-panel slot (WOT `BankNN`; indexes WeaponBar_SlotOffset_From_TopLeft_NN)
    pub parent: Option<usize>, // damage section that carries this gun; destroyed section => gun disabled
}
#[derive(Clone, Default)]
pub struct Section {
    pub label: String,
    pub layer: String, // section mesh node, e.g. NavyCutterShip_Layer1
    pub material: String,
    pub hp: f32,
    pub core_pct: f32,
    pub min: Vec3,
    pub max: Vec3,
    pub vital: bool,
    pub speed: bool,   // vitalToMaxVelocity
    pub turn: bool,    // vitalToManeuverability
    pub mission: bool, // vitalToMission (bases: what the mission's 'Vital Section damage' rules watch)
    /// WOT `swappable`: a destroyed section shows its "<A>Damage_<B>" mesh (and drops its guns). Station Montgomery's island is not.
    pub swappable: bool,
    pub tris: Vec<[Vec3; 3]>,
    /// How the section breaks away when the ship is destroyed (WOT `destructFx`); None for imports that predate it.
    pub destruct: Option<Destruct>,
    /// The piece that breaks off when the section is destroyed mid-fight (WOT `debrisMeshScene`): its GLB file name (found with
    /// `model`, in the hull's model space) and its pivot (bevy axes). None for sections without one and for older imports.
    pub debris: Option<(String, Vec3)>,
    /// Effect trailing that piece (WOT `debrisFx`, e.g. Falling_Debris).
    pub debris_fx: Option<String>,
    /// Neighbouring sections (indices) a destroyed section passes damage on to (WOT `adjacent`).
    pub adjacent: Vec<usize>,
    /// System tags (WOT `criticals`, e.g. "Rudder Linkage"); empty in imports that predate it.
    pub criticals: Vec<String>,
}
/// A section's part of a ship's final breakup (docs/re/effects.md "Ship destruction"): its mesh moves with the break-apart clip,
/// and once the clip passes `start` seconds it is hidden, with effect `fx` (if any) bursting at `point` (in the section's own frame,
/// bevy axes). `end` is not used (#964).
#[derive(Clone, Debug, PartialEq)]
pub struct Destruct {
    pub fx: Option<String>,
    pub start: f32,
    pub end: f32,
    pub point: Vec3,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Physics {
    pub mass: f32,
    pub thrust: f32,
    pub max_speed: f32,
    pub rot_friction: f32,
    pub max_ang_acc: f32,
}
#[derive(Clone)]
pub struct Class {
    pub name: String,
    /// What the class is as map scenery (`ship.json` `kind`, `takes_owner`, `armed`, else the name rule: `scenario::ClassKind`).
    pub kind: crate::scenario::ClassKind,
    pub race: String, // "Navy", "Pirate", ...
    /// A "Dark Matter" engine (ship.json `engine`): the Procyon ironclads. A draining nebula never slows such a hull.
    pub dark_matter: bool,
    pub skirmish: bool, // offered in the skirmish ship pickers
    pub glb: String,
    /// Retail mesh scene name (`scene` in ship.json): keys the scene's animation clips.
    pub scene: Option<String>,
    pub mounts: Vec<Mount>,
    pub sections: Vec<Section>,
    pub core_hp: f32,
    pub phys: Physics,
    pub centre: Vec3,
    pub radius: f32,
    /// Farthest corner of any section box from the ship origin: a shell farther than this from the hull cannot hit.
    pub hull_bound: f32,
    pub engage: f32,                                       // mean effective range of its guns; AI keeps about this distance
    pub flag: Option<(Vec3, Vec3)>,                        // pole attachment points: top, bottom (Bevy ship frame)
    pub engines: Vec<(Vec3, Quat, String, Option<usize>)>, // exhaust effect placements and the section each hangs on
    pub wake: Vec<(Vec3, String)>,                         // wake placements (Bevy ship frame) and their Trail effect, e.g. Wake_Medium; twin-hull ships have two
    pub explosion_fx: Option<String>,
    pub engine_snd: [Option<String>; 3], // loops for Half, Full, Emergency
    /// WOT 'Selected Indicator Percentage Of Radius': the selection ring's radius as a fraction of `radius`.
    pub ring: f32,
    /// AI 'Default SightRange'; the original's dock/focus "in range" test is this sight test (docs/re/docking-and-orders.md §1).
    pub sight: f32,
    /// 'Repair Effect Name': picks the repair time class and the effect played while docked.
    pub repair_fx: Option<String>,
    /// WOT 'Is Cloakable' (only the Procyon submersible).
    pub cloakable: bool,
    /// The cloak effects' mount points (Cloaking / DeCloaking, FullyCloaked): translation and rotation in hull space.
    pub cloak_points: Option<[(Vec3, Quat); 2]>,
    /// Fleet-screen facts from the WOT: 'Victory Point Cost', total crew posts ('Max number of ...'), display-name string id and
    /// ship-bar icon sprite.
    pub points: u32,
    pub crew_posts: u32,
    pub display_name: Option<String>,
    pub icon: Option<String>,
    /// Bow-to-stern length of the WOT collision box (MaxExtents.y - MinExtents.y); the dock routine sizes its approach legs with it.
    pub length: f32,
    /// How far the WOT collision box reaches forward of the hull's origin (MaxExtents.y): the hull term of the gravity pull
    /// (`blackhole::hull_factor`).
    pub bow: f32,
    /// Authored collision box in Bevy's local frame; inherited ship mods retain/override these physics fields.
    pub collision_bounds: [Vec3; 2],
    pub mass_centre: Vec3,
    /// WOT `Number of lifeboats`: boats left by a destroyed ship that has Create Lifeboats set (docs/re/lifeboats.md).
    pub lifeboats: u32,
    /// WOT `Is Lifeboat`, the only lifeboat test (`Ship_Navy_Lifeboat_Mission9` is a combat ship despite its name).
    pub is_lifeboat: bool,
    /// Collision bounding sphere (Bevy-frame centre, radius): the lifeboat pickup contact test.
    pub sphere: (Vec3, f32),
    /// The render bounding radius: the model's mesh layers' spheres merged (`ship.json` `render_radius`, else from the model). The
    /// meteor hit chance reads it (docs/re/nebula-landmark.md "Meteors", #977).
    pub render_radius: f32,
    /// Retail's "Distance to Start Sphere Picking": the camera distance from the sphere's centre at which the ship's own sails are
    /// solid (`sail_fade`). 0 when the data has none.
    pub pick_distance: f32,
    pub tow_points: [Vec3; 2], // TowerPoint (stern), ToweePoint (bow)
    pub homing_point: Vec3,
    /// Crew per post in boarding order (Gunners, Captains, First Mates, Navigators, Engineers, Riggers, Fighters, Lookouts) and the
    /// boarding points (`ship.json` `boarding`, else the model's BoardingEffectPoint nodes): `boarding::register` offers them for ships
    /// `data/boarding.json` does not list.
    pub crew: [u32; 8],
    pub boarding_points: Vec<Vec3>,
    /// Not retail: the crew places the ship's `crew_nodes` key gives (`data/crew_nodes.rs`), combined with the model's by the deck crews.
    pub crew_nodes: Vec<crew_nodes::CrewNode>,
    /// Not retail: the point lights the ship's `lights` key places on it (`data/lamps.rs`, `lamps.rs`).
    pub lamps: Vec<lamps::Lamp>,
}
impl Class {
    /// A class with no sections, guns or model, small hand-picked physics and a core of 100: what tests build on, and what a class the
    /// import lacks falls back to (`dragons::class`).
    pub fn bare(name: &str) -> Class {
        Class {
            name: name.into(),
            kind: crate::scenario::ClassKind::by_name(name),
            race: String::new(),
            dark_matter: false,
            skirmish: false,
            glb: String::new(),
            scene: None,
            mounts: vec![],
            sections: vec![],
            core_hp: 100.0,
            phys: Physics { mass: 10.0, thrust: 30.0, max_speed: 10.0, rot_friction: 1.0, max_ang_acc: 0.2 },
            centre: Vec3::ZERO,
            radius: 1.0,
            hull_bound: 1.0,
            engage: 0.0,
            flag: None,
            engines: vec![],
            wake: vec![],
            explosion_fx: None,
            engine_snd: [None, None, None],
            ring: 1.0,
            sight: 100.0,
            repair_fx: None,
            cloakable: false,
            cloak_points: None,
            points: 0,
            crew_posts: 0,
            display_name: None,
            icon: None,
            length: 2.0,
            bow: 1.0,
            collision_bounds: [Vec3::splat(-1.0), Vec3::splat(1.0)],
            mass_centre: Vec3::ZERO,
            lifeboats: 0,
            is_lifeboat: false,
            sphere: (Vec3::ZERO, 1.0),
            render_radius: 1.0,
            pick_distance: 0.0,
            tow_points: [Vec3::ZERO; 2],
            homing_point: Vec3::ZERO,
            crew: [0; 8],
            boarding_points: vec![],
            crew_nodes: vec![],
            lamps: vec![],
        }
    }
    /// The class's HUD icon of a bar ("ShipBar", "WeaponBar"): the WOT icon name (several classes share art, and names differ from
    /// class names, e.g. Ship_Navy_ManOWar -> Navy_Man_O_War), falling back to the class name.
    pub fn icon(&self, bar: &str) -> String {
        let art = self.icon.as_deref().and_then(|i| i.strip_prefix("ShipBar_ShipIcon_")).unwrap_or_else(|| self.name.trim_start_matches("Ship_"));
        format!("{bar}_ShipIcon_{art}")
    }
}

#[derive(Resource)]
pub struct Library {
    pub classes: Vec<Class>,
    pub guns: HashMap<String, GunDef>,
    pub bullets: HashMap<String, BulletDef>,
    /// Per ship type, the pool open skirmish maps name ships from (`ships/<id>/names.json`, WOT 'Available Unique Ship Name').
    pub names: HashMap<String, Vec<String>>,
    /// Mesh scene animation clips (`data/animations.json`).
    pub clips: crate::clips::Clips,
}
impl Library {
    /// What the map object type `ty` is: its class's resolved kind, or for a type with no class (most scenery, the wrecks) the
    /// name rule (`scenario::ClassKind`).
    pub fn kind_of(&self, ty: &str) -> crate::scenario::ClassKind {
        self.classes.iter().find(|c| c.name == ty).map_or_else(|| crate::scenario::ClassKind::by_name(ty), |c| c.kind)
    }
    pub fn index(&self, name: &str) -> usize {
        self.classes
            .iter()
            .position(|c| c.name == name)
            .unwrap_or_else(|| panic!("unknown ship {name}: not built (run tools/build_assets.sh {name}), or a map/mod names a ship without a ships/{name}/ folder"))
    }
}
pub fn num(v: &Value) -> f32 {
    v.as_f64().expect("number in ship json") as f32
}
/// Game frame (x starboard, y bow, z up) -> Bevy (x, z, -y), the same map as the GLB export.
pub fn conv(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, z, -y)
}
/// Bevy (x, y, z) -> game frame (x, -z, y): the inverse of [`conv`].
pub fn unconv(v: Vec3) -> [f64; 3] {
    [v.x as f64, -v.z as f64, v.y as f64]
}
pub fn conv_v(v: &Value) -> Vec3 {
    conv(num(&v[0]), num(&v[1]), num(&v[2]))
}

/// Test helpers: one gun or bullet entry through the typed path (panics with the error).
#[cfg(test)]
pub fn gun_def(g: &Value) -> GunDef {
    weapons::gun_from_value("", g.clone()).unwrap_or_else(|e| panic!("{e}"))
}
#[cfg(test)]
pub fn bullet_def(b: &Value) -> BulletDef {
    weapons::bullet_from_value("", b.clone()).unwrap_or_else(|e| panic!("{e}"))
}

/// A retail boolean field: the exporters keep WOT's "TRUE"/"FALSE" strings (any case); anything else is false.
pub fn wot_flag(v: &Value) -> bool {
    v.as_str().is_some_and(|x| x.eq_ignore_ascii_case("TRUE"))
}
/// A JSON file the game cannot run without: panics when it is missing or invalid, naming the file, its mod and the parse position.
pub fn read_json(path: &std::path::Path) -> Value {
    load::<Value>(path).unwrap_or_else(|e| panic!("{e}"))
}
/// An optional JSON file (settings, per-ship extras, data a feature can live without): `None` when missing or invalid.
/// Missing is quiet; present but not valid JSON prints one `error:` line naming the file, its mod and the position.
pub fn try_json(path: &std::path::Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(error) => {
            let error = DataError::Parse { path: path.to_path_buf(), source_mod: mod_of(path), error };
            eprintln!("error: {error}; ignoring the file");
            None
        }
    }
}
/// An optional typed JSON asset under the asset root (`rel`): `None` when missing, invalid JSON (reported by `try_json`) or not a `T`.
pub fn try_load<T: serde::de::DeserializeOwned>(rel: &str) -> Option<T> {
    try_load_at(&crate::assets_dir().join(rel))
}
/// `try_load` for an explicit path.
pub fn try_load_at<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Option<T> {
    serde_json::from_value(try_json(path)?).ok()
}
/// `hud/hud.json` of the active asset root (the retail HUD layout, mod-overlaid), read once per process: the overlay is fixed after
/// startup. `None` when missing or invalid (reported once, the HUD is not drawn).
pub fn hud_json() -> Option<std::sync::Arc<Value>> {
    static HUD: OnceLock<Option<std::sync::Arc<Value>>> = OnceLock::new();
    HUD.get_or_init(|| load_asset::<Value>("hud/hud.json", "the HUD is not drawn").map(Into::into)).clone()
}
/// Writes `path` whole or not at all: a temp file next to it (`.tmp` extension), then a rename, so a crash never leaves half a file.
pub fn write_atomic(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    let temp = path.with_extension("tmp");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&temp, contents)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}
/// A map's `maps/<id>/map.json`, if that map was imported.
pub fn map_json(id: &str) -> Option<Value> {
    try_json(&crate::assets_dir().join(format!("maps/{id}/map.json")))
}

/// Every gun and bullet definition (`data/weapons/*.json`), shared by all ships. Fail-fast, naming the file, entry and field.
pub fn load_weapons(root: &std::path::Path) -> (HashMap<String, GunDef>, HashMap<String, BulletDef>) {
    weapons::try_load_weapons(root).unwrap_or_else(|e| panic!("{e}"))
}

/// Ship ids: the folders of `ships/` that hold a `ship.json`, sorted.
pub fn ship_ids(root: &std::path::Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(root.join("ships"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("ship.json").is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    ids.sort();
    ids
}

impl Library {
    /// Loads every `ships/<id>/` folder and `data/weapons` from the (mod-overlaid) asset root.
    /// Panics on bad data (tests, tools that want the message in a failing assertion); the game uses `try_load` and exits cleanly.
    pub fn load(root: &std::path::Path) -> Library {
        Self::try_load(root).unwrap_or_else(|e| panic!("{e}"))
    }

    /// `load` that returns the first error (it names the file, the mod that provided it and the field) instead of panicking.
    pub fn try_load(root: &std::path::Path) -> Result<Library, String> {
        let lib = Self::read(root)?;
        for c in &lib.classes {
            crate::boarding::register(&c.name, c.crew, &c.boarding_points);
        }
        Ok(lib)
    }

    /// `try_load` without telling the boarding tables about its ships: for a library that is only looked at, not played (the Mods
    /// screen's gameplay check of a mod that is not on).
    pub fn read(root: &std::path::Path) -> Result<Library, String> {
        let ids = ship_ids(root);
        if ids.is_empty() {
            return Err(format!("no ships in {}/ships; run tools/build_assets.sh", root.display()));
        }
        let (guns, bullets) = weapons::try_load_weapons(root)?;
        let classes = ids.iter().map(|n| try_load_class(root, n, &guns)).collect::<Result<Vec<Class>, String>>()?;
        weapons::check_weapon_refs(classes.iter().flat_map(|c| c.mounts.iter().map(|m| (c.name.as_str(), m.gun.as_str()))), &guns, &bullets)?;
        let names = ids.iter().filter_map(|n| Some((n.clone(), try_load_at(&root.join(format!("ships/{n}/names.json")))?))).collect();
        Ok(Library { classes, guns, bullets, names, clips: crate::clips::load(root) })
    }
}

/// The untyped readers the typed `weapons` path replaced, kept to prove the two agree on all retail and mod data.
#[cfg(test)]
mod legacy {
    use super::*;

    /// The asteroid reader before `asteroids`, on an already parsed file.
    pub fn asteroids(doc: &Value) -> HashMap<String, AsteroidDef> {
        let defs: HashMap<_, _> = doc
            .as_object()
            .expect("Asteroid type map")
            .iter()
            .map(|(name, d)| {
                let num = |key: &str| {
                    let v = d[key].as_f64().unwrap_or_else(|| panic!("Asteroid number {name}: {key} (re-run the asset importer)")) as f32;
                    assert!(v.is_finite() && v > 0.0, "Invalid asteroid {name}: {key}");
                    v
                };
                let text = |key: &str| d[key].as_str().expect("Asteroid string").to_string();
                let children: Vec<_> = d["children"].as_array().expect("Asteroid children").iter().map(|v| v.as_str().expect("Asteroid child").to_string()).collect();
                assert_eq!(children.len(), 10, "Asteroid death slots: {name}");
                (
                    name.clone(),
                    AsteroidDef {
                        scene: text("scene"),
                        hp: num("hp"),
                        mass: num("mass"),
                        radius: num("radius"),
                        acceleration: num("acceleration"),
                        children,
                        effect: text("effect"),
                    },
                )
            })
            .collect();
        fn visit(name: &str, defs: &HashMap<String, AsteroidDef>, ancestors: &mut Vec<String>) {
            assert!(!ancestors.iter().any(|a| a == name), "Cyclic asteroid breakup: {name}");
            let d = defs.get(name).unwrap_or_else(|| panic!("Unknown asteroid child: {name}"));
            ancestors.push(name.into());
            for child in d.children.iter().filter(|c| !c.is_empty()) {
                visit(child, defs, ancestors);
            }
            ancestors.pop();
        }
        for name in defs.keys() {
            visit(name, &defs, &mut vec![]);
        }
        defs
    }

    /// `name` gives the defaults of `icon` and `display_name`; the bullet's part (`link_bullets`) is not filled.
    pub fn gun_def(name: &str, g: &Value) -> GunDef {
        let pair = |v: &Value| serde_json::from_value::<[String; 2]>(v.clone()).ok();
        GunDef {
            mount_type: g["Mount Type"].as_str().map(normal_mount_type),
            points: g["Victory Point Cost"].as_u64().and_then(|v| u32::try_from(v).ok()),
            exclusion: g["Exclusion Race"].as_str().filter(|s| *s != "None").map(String::from),
            point_defense: g["Is PointDefense Gun"].as_bool().unwrap_or(false),
            torpedo_launcher: g["Is TorpedoLauncher Gun"].as_bool().unwrap_or(false),
            muzzle: num(&g["MuzzleSpeed"]),
            reload: num(&g["TimeBetweenBursts"]),
            burst: g["BulletsPerBurst"].as_u64().unwrap() as u32,
            burst_reload: num(&g["DuringBurstReloadTime"]),
            dev_per_shot: g["CalculateAccuracyDeviationDuringBurst"].as_bool().unwrap_or(false),
            range: [num(&g["EffectiveRange_Range"]), num(&g["LongRange_Range"]), num(&g["MaximumRange_Range"])],
            ricochet: ["EffectiveRange", "LongRange", "MaximumRange"].map(|b| g[format!("{b}_RicochetFactor")].as_f64().unwrap_or(0.0) as f32),
            deviation: [num(&g["EffectiveRange_AccuracyDeviation"]), num(&g["LongRange_AccuracyDeviation"]), num(&g["MaximumRange_AccuracyDeviation"])],
            gravity: g["BulletAffectedByGravity"].as_bool().unwrap(),
            bullet: g["BulletTypeName_Primary"].as_str().unwrap().into(),
            secondary: g["BulletTypeName_Secondary"].as_str().filter(|b| *b != "NoBulletType").map(String::from),
            bullet_torpedo: false,
            bullet_mine: false,
            indirect: g["Is Lobbing Gun"].as_bool().unwrap_or_else(|| !name.contains("Harpoon") && ["GravCharge", "Mortar", "Mine"].iter().any(|n| name.contains(n))),
            grapple: g["BulletTypeName_Secondary"].as_str().map_or(name.contains("Harpoon"), |b| b != "NoBulletType"),
            icon: g["icon"].as_str().map_or_else(|| weapons::default_icon(name), String::from),
            display_name: g["display_name"].as_str().map_or_else(|| weapons::default_display_name(name), String::from),
            lob_cursor: pair(&g["lob_cursor"]),
            lob_marker: pair(&g["lob_marker"]),
            base: g["visual"]["base"].as_str().map(String::from),
            barrel: g["visual"]["barrel"].as_str().map(String::from),
            pivot: conv_v(&g["visual"]["pivot"]),
            muzzles: g["visual"]["muzzles"].as_array().unwrap().iter().map(conv_v).collect(),
            yaw_speed: num(&g["HorizontalRotationSpeed"]),
            pitch_speed: num(&g["VerticalRotationSpeed"]),
            pitch_limits: [num(&g["VerticalMinAngle"]), num(&g["VerticalMaxAngle"])],
            muzzle_fx: g["MuzzleFlashEffect"].as_str().map(String::from),
            sound: g["SoundName"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(|s| (s.into(), g["SoundVolume"].as_f64().unwrap_or(1.0) as f32, g["SoundMaxDistance"].as_f64().unwrap_or(600.0) as f32)),
            lob: (g["Is Lobbing Gun"] == true).then(|| g["LobAngle"].as_f64().unwrap_or(0.785) as f32),
            cloak_fire: g["Can Be Fired While Cloaked"].as_bool().unwrap_or_else(|| {
                let b = g["BulletTypeName_Primary"].as_str().unwrap_or_default();
                b.starts_with("Bullet_Torpedo") || b == "Bullet_Gattling"
            }),
            beam: beam(&g["beam"]),
        }
    }

    fn beam(b: &Value) -> Option<BeamDef> {
        let f = |k: &str, d: f64| b[k].as_f64().unwrap_or(d) as f32;
        let c = |i: usize, d: f64| b["color"][i].as_f64().unwrap_or(d) as f32;
        b.is_object().then(|| BeamDef {
            charge: f("charge", 1.5).max(0.0),
            duration: f("duration", 3.0).max(0.0),
            tick: f("tick", 0.25).max(0.02),
            ramp: f("ramp", 0.0).max(0.0),
            max_power: f("max_power", 1.0).max(1.0),
            width: f("width", 0.4).max(0.01),
            color: [c(0, 0.5), c(1, 1.5), c(2, 2.0)],
        })
    }

    /// `name` gives the name-rule defaults (torpedo, mine, lob art) of a bullet without the data key.
    pub fn bullet_def(name: &str, b: &Value) -> BulletDef {
        let mut def = bullet_def_keys(b);
        def.torpedo |= name.starts_with("Bullet_Torpedo");
        const ORDER: [&str; 14] = [
            "Harpoon",
            "GravCharge",
            "EnergyNet",
            "Gattling",
            "ArcturianFire",
            "NovaMortar",
            "StarMortar",
            "StarMine",
            "Torpedo",
            "Lancer",
            "Plasma",
            "Carronade",
            "Mortar",
            "Mine",
        ];
        let family = ORDER.into_iter().find(|n| name.contains(n));
        def.mine |= matches!(family, Some("StarMine" | "Mine"));
        // The Nova mortar's split (the untyped reader had no `cluster` key).
        def.cluster = if def.payload.nova { vec![Separation::nova()] } else { vec![] };
        def.lob_art = crate::data::default_lob_art(&def.payload);
        if def.lob_art.is_none() {
            def.lob_art = crate::data::default_lob_art(&match family.unwrap_or_default() {
                "GravCharge" => Payload { grav: Some(GravDef { radius: 0.0, duration: 0.0, magnitude: 0.0 }), ..default() },
                "NovaMortar" => Payload { nova: true, ..default() },
                "StarMortar" => Payload { blast: Some(BlastDef { radius: 0.0, duration: 0.0 }), ..default() },
                _ => Payload::default(),
            });
        }
        def
    }

    fn bullet_def_keys(b: &Value) -> BulletDef {
        let physics = b["physics"].as_object().map(|p| {
            let get = |key: &str| p[key].as_f64().unwrap_or(f64::NAN) as f32;
            let physics = Physics {
                mass: get("Mass"),
                thrust: get("MaxThrust"),
                max_speed: get("MaxSpeed"),
                rot_friction: get("RotationalFriction"),
                max_ang_acc: get("MaxAngularAcceleration"),
            };
            assert!(
                [physics.mass, physics.thrust, physics.max_speed, physics.max_ang_acc].iter().all(|v| v.is_finite() && *v > 0.0)
                    && physics.rot_friction.is_finite()
                    && physics.rot_friction >= 0.0,
                "Invalid bullet physics"
            );
            physics
        });
        BulletDef {
            physics,
            glb: b["glb"].as_str().map(String::from),
            lifetime: num(&b["lifetime"]),
            hitpoints: b["hitpoints"].as_f64().unwrap_or(1.0) as f32,
            impact_vol: num(&b["impact_vol"]),
            impact_max: num(&b["impact_max"]),
            impact_snd: b["impact_snd"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(m, v)| (m.clone(), v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()))
                .collect(),
            torpedo: physics.is_some(),
            mine: b["mine"].is_object(),
            lob_art: None,
            cluster: vec![],
            detonate: false,
            repair: None,
            net: b["net"].as_object().map(|n| (n["duration"].as_f64().unwrap_or(0.0) as f32, n["dissipated"].as_f64().unwrap_or(0.0) as f32)),
            hit_fx: b["hit_fx"].as_str().map(String::from),
            bullet_fx: b["bullet_fx"].as_str().map(String::from),
            payload: {
                let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
                match (b["kind"].as_str().unwrap_or(""), &b["blast"], &b["mine"]) {
                    (_, _, m) if m.is_object() => Payload { mine: Some(MineDef { sight: f(m, "sight"), speed: f(m, "speed") }), ..default() },
                    ("NovaMortar", ..) => Payload { nova: true, ..default() },
                    // 40000: the retail value, for imports made before `magnitude` was exported.
                    ("GravCharge", bl, _) => {
                        let grav = GravDef { radius: f(bl, "radius"), duration: f(bl, "duration"), magnitude: bl["magnitude"].as_f64().map_or(40000.0, |m| m as f32) };
                        Payload { grav: Some(grav), ..default() }
                    }
                    (_, bl, _) if bl.is_object() => Payload { blast: Some(BlastDef { radius: f(bl, "radius"), duration: f(bl, "duration") }), ..default() },
                    _ => Payload::default(),
                }
            },
            travel_snd: b["travel_snd"].as_array().and_then(|a| Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32))),
            decal: b["decal"].as_str().and_then(|d| ["Small", "Medium", "Large"].iter().position(|x| *x == d)).map(|i| i as u8),
            ricochet_snd: b["ricochet_snd"].as_object().map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            damage: {
                // Mod bullets may omit materials: missing ones deal no damage instead of panicking in `shells`.
                let mut d: HashMap<String, [f32; 5]> = crate::combat::MATERIALS.iter().map(|m| (m.to_string(), [0.0; 5])).collect();
                d.extend(b["damage"].as_object().unwrap().iter().map(|(m, d)| (m.clone(), [num(&d[0]), num(&d[1]), num(&d[2]), num(&d[3]), num(&d[4])])));
                d
            },
        }
    }
}

#[cfg(test)]
mod weapons_equivalence {
    use super::*;

    /// Both readers on every entry of the two tables.
    fn assert_alike(guns: &serde_json::Map<String, Value>, bullets: &serde_json::Map<String, Value>, what: &str) {
        for (name, g) in guns {
            let old = legacy::gun_def(name, g);
            assert_eq!(weapons::gun_from_value(name, g.clone()).unwrap_or_else(|e| panic!("{what}: {e}")), old, "{what}: gun {name}");
        }
        for (name, b) in bullets {
            let old = legacy::bullet_def(name, b);
            let mut new = weapons::bullet_from_value(name, b.clone()).unwrap_or_else(|e| panic!("{what}: {e}"));
            // `cluster` and `detonate` are keys only the typed reader knows (#257).
            if b.get("cluster").is_some() {
                new.cluster = old.cluster.clone();
            }
            if b.get("detonate").is_some() {
                new.detonate = old.detonate;
            }
            // So are `gravity` and `repair`, and the untyped reader let `mine` win over `blast` (#257 step 5).
            if b.get("gravity").is_some() || (b.get("mine").is_some() && b.get("blast").is_some()) {
                new.payload = old.payload;
            }
            if b.get("repair").is_some() {
                new.repair = old.repair.clone();
            }
            assert_eq!(new, old, "{what}: bullet {name}");
        }
    }

    /// The typed reader gives exactly what the untyped one gave, on the imported retail tables and on every `mods/` weapon file
    /// (merged over retail, as the overlay does).
    #[test]
    #[ignore = "needs imported assets"]
    fn typed_guns_and_bullets_equal_the_untyped_readers_on_retail_and_mod_data() {
        let weapons = crate::assets_dir().join("data/weapons");
        let (Some(guns), Some(bullets)) = (try_json(&weapons.join("guns.json")), try_json(&weapons.join("bullets.json"))) else {
            eprintln!("skipped: no imported data/weapons");
            return;
        };
        let (guns, bullets) = (guns.as_object().unwrap().clone(), bullets.as_object().unwrap().clone());
        assert!(!guns.is_empty() && !bullets.is_empty());
        assert_alike(&guns, &bullets, "retail");
        let (retail_guns, retail_bullets) = weapons::try_load_weapons(crate::assets_dir()).unwrap();
        assert_eq!((retail_guns.len(), retail_bullets.len()), (guns.len(), bullets.len()));
        let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let mut seen = 0;
        for m in std::fs::read_dir(mods).unwrap().flatten() {
            let mut merged = |file: &str, base: &serde_json::Map<String, Value>| {
                let mut v = Value::Object(base.clone());
                if let Some(over) = try_json(&m.path().join("data/weapons").join(file)) {
                    seen += 1;
                    crate::modding::merge(&mut v, &over);
                }
                let mut entries = v.as_object().unwrap().clone();
                assert_eq!(weapons::extend_entries(&mut entries), vec![], "{file}");
                entries
            };
            let (g, b) = (merged("guns.json", &guns), merged("bullets.json", &bullets));
            assert_alike(&g, &b, &m.file_name().to_string_lossy());
        }
        eprintln!("compared retail and {seen} mod weapon file(s)");
    }
}

#[cfg(test)]
mod asteroids_equivalence {
    use super::*;

    fn typed(doc: &Value) -> HashMap<String, AsteroidDef> {
        asteroids::build(serde_json::from_value(doc.clone()).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The typed reader gives exactly what the untyped one gave, on the imported retail table and on every `mods/` asteroid file
    /// (merged over retail, as the overlay does).
    #[test]
    #[ignore = "needs imported assets"]
    fn typed_asteroids_equal_the_untyped_reader_on_retail_and_mod_data() {
        let Some(retail) = try_json(&crate::assets_dir().join("data/asteroids.json")) else {
            eprintln!("skipped: no imported data/asteroids.json");
            return;
        };
        assert_eq!(typed(&retail), legacy::asteroids(&retail), "retail");
        assert!(!typed(&retail).is_empty());
        let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let mut seen = 0;
        for m in std::fs::read_dir(mods).unwrap().flatten() {
            let Some(over) = try_json(&m.path().join("data/asteroids.json")) else { continue };
            seen += 1;
            let mut merged = retail.clone();
            crate::modding::merge(&mut merged, &over);
            assert_eq!(typed(&merged), legacy::asteroids(&merged), "{}", m.file_name().to_string_lossy());
        }
        eprintln!("compared retail and {seen} mod asteroid file(s)");
    }
}

#[cfg(test)]
mod bullet_tests {
    #[test]
    fn missing_materials_deal_no_damage_instead_of_panicking() {
        let b = serde_json::json!({"lifetime": 1, "impact_vol": 1, "impact_max": 1, "impact_snd": {}, "damage": {"Wood": [1, 2, 0, 0, 0]}});
        let d = super::bullet_def(&b).damage;
        assert_eq!(d["Wood"][1], 2.0);
        assert_eq!(d["Stone"], [0.0; 5]);
    }
}

#[cfg(test)]
mod lifeboat_tests {
    use super::*;

    #[test]
    #[ignore = "needs imported assets"]
    fn lifeboat_class_fields_load_and_default_for_mods_that_omit_them() {
        let lib = Library::load(crate::assets_dir());
        let c = |n: &str| &lib.classes[lib.index(n)];
        for race in ["Navy", "Civilian", "Pirate", "Procyon"] {
            assert!(c(&format!("Ship_{race}_Lifeboat")).is_lifeboat, "{race}");
        }
        assert!(!c("Ship_Navy_Lifeboat_Mission9").is_lifeboat, "flag, not name");
        assert_eq!([c("Ship_Pirate_Schooner").lifeboats, c("Ship_Pirate_Sloop").lifeboats, c("Ship_Procyon_Dreadnought").lifeboats], [2, 1, 0]);
        let (centre, radius) = c("Ship_Navy_Lifeboat").sphere;
        assert_eq!((centre, radius), (Vec3::new(0.0, 1.0, 0.0), 2.0)); // game (0,0,1) -> Bevy (0,1,0)
        assert_eq!(c("Ship_Navy_Cutter").sphere.1, 12.0);
        // A mod ship.json without the new keys is an ordinary ship with the old derived bounds.
        let root = std::env::temp_dir().join(format!("procyon-lifeboat-defaults-{}", std::process::id()));
        std::fs::create_dir_all(root.join("ships/Ship_Navy_Cutter")).unwrap();
        let mut j = read_json(&crate::assets_dir().join("ships/Ship_Navy_Cutter/ship.json"));
        for k in ["lifeboats", "is_lifeboat", "response", "sphere"] {
            j.as_object_mut().unwrap().remove(k);
        }
        std::fs::write(root.join("ships/Ship_Navy_Cutter/ship.json"), j.to_string()).unwrap();
        std::fs::copy(crate::assets_dir().join("ships/Ship_Navy_Cutter/geometry.json"), root.join("ships/Ship_Navy_Cutter/geometry.json")).unwrap();
        let old = load_class(&root, "Ship_Navy_Cutter", &lib.guns);
        assert_eq!((old.lifeboats, old.is_lifeboat, old.sphere), (0, false, (old.centre, old.radius)));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glb(json: &[u8]) -> Vec<u8> {
        let mut b = b"glTF".to_vec();
        b.extend(2u32.to_le_bytes());
        b.extend(0u32.to_le_bytes()); // total length: not checked
        b.extend((json.len() as u32).to_le_bytes());
        b.extend(b"JSON");
        b.extend(json);
        b
    }

    #[test]
    fn glb_json_reads_the_json_chunk_and_rejects_bad_headers() {
        let ok = glb(br#"{"nodes":[]}"#);
        let (doc, end) = glb_json(&ok).unwrap();
        assert!(doc["nodes"].is_array());
        assert_eq!(end, ok.len());
        let mut wrong_magic = ok.clone();
        wrong_magic[0] = b'X';
        assert!(glb_json(&wrong_magic).is_none());
        assert!(glb_json(&ok[..ok.len() - 1]).is_none(), "truncated chunk");
        assert!(glb_json(b"glTF").is_none());
    }

    #[test]
    fn wot_flags_accept_any_case_and_nothing_else() {
        for (v, want) in
            [(serde_json::json!("TRUE"), true), (serde_json::json!("True"), true), (serde_json::json!("FALSE"), false), (serde_json::json!(true), false), (Value::Null, false)]
        {
            assert_eq!(wot_flag(&v), want, "{v}");
        }
    }

    #[test]
    fn game_axes_map_to_bevy_like_the_glb_export() {
        assert_eq!(conv(1.0, 2.0, 3.0), Vec3::new(1.0, 3.0, -2.0));
        assert_eq!(crate::game_to_bevy(&serde_json::json!([1.0, 2.0, 3.0])), conv(1.0, 2.0, 3.0));
        assert_eq!(crate::game_to_bevy(&serde_json::json!([1.0])), Vec3::new(1.0, 0.0, 0.0), "missing components read as 0");
    }
}

#[cfg(test)]
mod write_atomic_tests {
    #[test]
    fn a_save_replaces_the_file_and_leaves_no_temp_behind() {
        let dir = std::env::temp_dir().join(format!("procyon-atomic-{}", std::process::id())).join("nested");
        let path = dir.join("settings.json");
        super::write_atomic(&path, r#"{"master": 3}"#).unwrap();
        super::write_atomic(&path, r#"{"master": 4}"#).unwrap();
        assert_eq!(super::try_json(&path).unwrap()["master"], 4);
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["settings.json"], "no temp file stays");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

#[cfg(test)]
mod load_or_base_tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize, Debug, PartialEq)]
    struct Bar {
        width: f32,
    }

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("procyon-load-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_absent_file_is_none_and_a_good_file_reads_with_unknown_fields_allowed() {
        let d = dir("good");
        assert_eq!(load_or_base::<Bar>(&d.join("none.json"), None, "x"), None);
        std::fs::write(d.join("a.json"), r#"{"width": 3, "extra": [1]}"#).unwrap();
        assert_eq!(load_or_base::<Bar>(&d.join("a.json"), None, "x"), Some(Bar { width: 3.0 }));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn try_json_keeps_its_results_for_missing_and_invalid_files() {
        let d = dir("try");
        std::fs::write(d.join("good.json"), r#"{"width": 3}"#).unwrap();
        std::fs::write(d.join("bad.json"), "width: 3").unwrap();
        std::fs::write(d.join("type.json"), r#"{"width": "wide"}"#).unwrap();
        assert_eq!(try_json(&d.join("good.json")), Some(serde_json::json!({"width": 3})));
        assert_eq!(try_json(&d.join("missing.json")), None);
        assert_eq!(try_json(&d.join("bad.json")), None);
        assert_eq!(try_load_at::<Bar>(&d.join("good.json")), Some(Bar { width: 3.0 }));
        assert_eq!(try_load_at::<Bar>(&d.join("type.json")), None);
        assert_eq!(try_load_at::<Bar>(&d.join("bad.json")), None);
        assert_eq!(try_load_at::<Bar>(&d.join("missing.json")), None);
        let e = std::panic::catch_unwind(|| read_json(&d.join("bad.json"))).unwrap_err();
        let msg = e.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(msg.contains("bad.json") && msg.contains("line 1 column"), "{msg}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_asset_index_finds_sounds_by_lower_case_stem_and_models_by_file_name() {
        let d = dir("index");
        for f in ["sound/ui/Click.ogg", "sound/ui/note.txt", "maps/m1/speech/Line_01.ogg", "maps/m1/other/Skip.ogg", "models/ships/Hull.glb"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "x").unwrap();
        }
        let index = AssetIndex::scan(&d);
        let mut sounds: Vec<_> = index.sounds.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        sounds.sort();
        assert_eq!(sounds, [("click", "sound/ui/Click.ogg"), ("line_01", "maps/m1/speech/Line_01.ogg")]);
        assert_eq!(index.models.get("Hull.glb").map(String::as_str), Some("models/ships/Hull.glb"));
        assert_eq!(index.models.len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_bad_file_is_skipped_and_the_base_file_is_kept() {
        let d = dir("bad");
        std::fs::write(d.join("syntax.json"), "width: 3").unwrap();
        std::fs::write(d.join("type.json"), r#"{"width": "wide"}"#).unwrap();
        std::fs::write(d.join("base.json"), r#"{"width": 9}"#).unwrap();
        for bad in ["syntax.json", "type.json"] {
            assert_eq!(load_or_base::<Bar>(&d.join(bad), Some(&d.join("base.json")), "x"), Some(Bar { width: 9.0 }), "{bad}");
            assert_eq!(load_or_base::<Bar>(&d.join(bad), Some(&d.join("missing.json")), "x"), None, "{bad}: no base file, no panic");
            assert_eq!(load_or_base::<Bar>(&d.join(bad), Some(&d.join(bad)), "x"), None, "{bad}: the same file is not its own base");
        }
        let e = load::<Bar>(&d.join("type.json")).unwrap_err().to_string();
        assert!(e.contains("type.json") && e.contains("invalid type") && e.contains("line 1 column"), "names the file and the field's problem: {e}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
