//! Ship JSON schemas; conversion keeps source ordering and the existing game-to-Bevy mapping.
use super::*;
use bevy::math::DVec3;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

pub mod derive;
pub mod resolved;
use super::crew_nodes;
use super::lamps;

/// Preserve authored section/mount order: parent indices and weapon banks depend on it.
fn ordered<'de, D, T>(deserializer: D) -> Result<Vec<(String, T)>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Entries<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
        type Value = Vec<(String, T)>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object keyed by label")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut entries: Vec<(String, T)> = Vec::new();
            while let Some(label) = map.next_key::<String>()? {
                let value = map.next_value().map_err(|e| serde::de::Error::custom(format!("{label}: {e}")))?;
                if let Some((_, previous)) = entries.iter_mut().find(|(key, _)| *key == label) {
                    *previous = value;
                } else {
                    entries.push((label, value));
                }
            }
            Ok(entries)
        }
    }
    deserializer.deserialize_map(Entries(std::marker::PhantomData))
}

/// `ships/<Id>/ship.json` (layout and defaults: docs/data-format.md "ship.json keys"). Unknown keys are allowed and ignored.
#[derive(Deserialize, JsonSchema)]
// `x-groups`: the form sections, in order; each key names its own with `x-group` (`authoring::schemas` publishes both).
#[schemars(title = "ship.json", extend("x-groups" = ["Basics", "Combat", "Movement", "Look and sound", "Advanced"]))]
pub(super) struct ShipDoc {
    /// Editor hint: the schema this file follows. Ignored by the loader.
    #[serde(rename = "$schema", default)]
    #[schemars(title = "Schema", extend("x-group" = "Advanced"))]
    _schema: Option<String>,
    /// Not retail: the ship folder whose `geometry.json` this ship uses (default: its own folder; a class that `extends` another and has no
    /// `geometry.json` of its own gets its parent's, written here by the merge).
    #[schemars(title = "Geometry from ship", extend("x-ref" = "ship_class", "x-group" = "Advanced"))]
    geometry: Option<String>,
    /// Not retail: the ship folder whose `model.glb` this ship uses (default: its own folder; a class that `extends` another and has no
    /// `model.glb` of its own gets its parent's, written here by the merge).
    #[schemars(title = "Model from ship", extend("x-ref" = "ship_class", "x-group" = "Look and sound"))]
    model: Option<String>,
    /// Name of the scene the ship appears in on the fleet screen; none when absent. With no `model.glb` of its own the ship is drawn
    /// with the model `<scene>.glb` under `models/`, and with no `geometry.json` either it takes its layers and hardpoints from that
    /// model (a base drawn as map scenery).
    #[schemars(title = "Fleet screen scene", extend("x-ref" = "model", "x-group" = "Basics"))]
    scene: Option<String>,
    /// Race of the hull (empty when absent).
    #[serde(default)]
    #[schemars(title = "Race", extend("x-ref" = "race", "x-group" = "Basics"))]
    race: String,
    /// Engine type, retail `EngineType`: "Solar Sail" (the default) or "Dark Matter" (the Procyon ironclads). The lookout's line for a
    /// sighted Procyon ship reads it, and a draining nebula never slows a Dark Matter hull.
    #[serde(default, deserialize_with = "crate::data::lenient")]
    #[schemars(title = "Engine type", extend("x-group" = "Basics"))]
    engine: Option<String>,
    /// `true`: the ship is offered on the fleet screen (default `false`).
    #[serde(default)]
    #[schemars(title = "On the fleet screen", extend("x-group" = "Basics"))]
    skirmish: bool,
    /// Core hit points. Default: with a model, a quarter of the hull sections' HP (at least 50); without one, 100.
    #[schemars(title = "Core hit points", extend("x-group" = "Combat"))]
    core_hp: Option<f64>,
    /// Physics; a missing value is the PROVISIONAL default (about a Navy Cutter's: Mass 4000, MaxThrust 60000, MaxSpeed 8, RotationalFriction 20, MaxAngularAcceleration 3).
    #[serde(default)]
    #[schemars(title = "Physics", extend("x-group" = "Movement"))]
    physics: ShipPhysics,
    /// Hull sections by label, in order. Default: built from the model's layers. Each needs `layer`, `material`, `hp`, `core_pct`, `vital_ship`, `vital_speed`, `vital_turn`.
    #[serde(default, deserialize_with = "ordered")]
    #[schemars(with = "BTreeMap<String, SectionDoc>")]
    #[schemars(title = "Hull sections", extend("x-group" = "Combat"))]
    sections: Vec<(String, SectionDoc)>,
    /// Gun mounts by label, in order. Each needs `gun` (a key of `guns.json`) and `arc_deg`; `pos`/`rot` default to the model's hardpoint node of that name.
    #[serde(default, deserialize_with = "ordered")]
    #[schemars(with = "BTreeMap<String, MountDoc>")]
    #[schemars(title = "Gun mounts", extend("x-group" = "Combat"))]
    guns: Vec<(String, MountDoc)>,
    /// Engine ports. Default: from the model's `EnginePortPlacement` nodes.
    #[schemars(title = "Engine ports", extend("x-group" = "Movement"))]
    engines: Option<Vec<EngineDoc>>,
    /// Wake emitters. Default: from the model's `WakePlacement` nodes.
    #[schemars(title = "Wakes", extend("x-group" = "Look and sound"))]
    wakes: Option<Vec<WakeDoc>>,
    /// Flag attachment points. Default: from the model's `FlagAttachmentPoint` nodes.
    #[schemars(title = "Flags", extend("x-group" = "Look and sound"))]
    flags: Option<Vec<FlagDoc>>,
    /// Effect played when the ship blows up. Default: by race and size.
    #[schemars(title = "Explosion effect", extend("x-ref" = "effect", "x-group" = "Look and sound"))]
    explosion_fx: Option<String>,
    /// Engine sound names. Default: by race and size.
    #[schemars(title = "Engine sounds", extend("x-ref" = "sound", "x-group" = "Look and sound"))]
    engine_snd: Option<Vec<Option<String>>>,
    /// Selection ring size (default 0.65).
    #[schemars(title = "Selection ring size", extend("x-group" = "Look and sound"))]
    ring: Option<f64>,
    /// AI sight range (default 400).
    #[schemars(title = "Sight range", extend("x-group" = "Combat"))]
    sight: Option<f64>,
    /// Effect played while the ship is repaired. Default: by race and size.
    #[schemars(title = "Repair effect", extend("x-ref" = "effect", "x-group" = "Look and sound"))]
    repair_fx: Option<String>,
    /// Whether the ship can cloak. Default: `true` only for ids containing `Submersible`.
    #[schemars(title = "Can cloak", extend("x-group" = "Combat"))]
    cloakable: Option<bool>,
    /// Retired (read and ignored): a nebula's drain now spares the hulls whose `engine` is "Dark Matter", as the original does.
    #[schemars(title = "Burns fuel (retired)", extend("x-group" = "Movement"))]
    #[allow(dead_code, reason = "a retired mod key, still accepted so format-1 ship files keep loading")]
    fuel: Option<bool>,
    /// Fleet cost in victory points (default 0).
    #[serde(default)]
    #[schemars(title = "Victory point cost", extend("x-group" = "Basics"))]
    points: u64,
    /// Crew posts by role (`Gunners`, `Captains`, `First Mates`, `Navigators`, `Engineers`, `Riggers`, `Fighters`, `Lookouts`). Default: one gunner per two guns, a captain, mate, navigator, engineer, a rigger per sail, a fighter or two.
    #[schemars(title = "Crew posts", extend("x-group" = "Combat"))]
    crew_posts: Option<HashMap<String, u64>>,
    /// Name shown for the hull: a key of the game's strings. Default (also for a value that is not such a key): the ship id without
    /// `Ship_`, `_` read as spaces.
    #[schemars(title = "Name", extend("x-ref" = "string_id", "x-group" = "Basics"))]
    display_name: Option<String>,
    /// Icon name. Default: named from the ship id.
    #[schemars(title = "Icon", extend("x-ref" = "ship_icon", "x-group" = "Basics"))]
    icon: Option<String>,
    /// Number of lifeboats (default 0).
    #[serde(default)]
    #[schemars(title = "Lifeboats", extend("x-group" = "Combat"))]
    lifeboats: u64,
    /// `true` for a lifeboat hull (default `false`).
    #[serde(default)]
    #[schemars(title = "Is a lifeboat", extend("x-group" = "Combat"))]
    is_lifeboat: bool,
    /// Bounding sphere. Default: from the model.
    #[schemars(title = "Bounding sphere", extend("x-group" = "Advanced"))]
    sphere: Option<SphereDoc>,
    /// The render bounding radius: each mesh layer's box sphere (centre, half the diagonal) at its node position minus its pivot,
    /// merged one layer at a time in scene order. The meteor hit chance reads it. Default: from the model's mesh nodes in their order.
    #[schemars(title = "Render radius", extend("x-group" = "Advanced"))]
    render_radius: Option<f64>,
    /// Not retail: crew places for deck crews, added to the model's `Crew_*` nodes (a node of the same name replaces the model's).
    #[serde(default)]
    #[schemars(title = "Crew places", extend("x-group" = "Advanced"))]
    crew_nodes: Vec<crew_nodes::CrewNodeDoc>,
    /// Not retail: point lights on the ship (lanterns, lit windows), each optionally going out with the section it names.
    #[serde(default)]
    #[schemars(title = "Lights", extend("x-group" = "Look and sound"))]
    lights: Vec<lamps::LampDoc>,
    /// Not retail: where a tow line attaches, ship frame, game axes. When present it wins over the model's `TowerPoint` / `ToweePoint` nodes.
    #[schemars(title = "Tow points", extend("x-group" = "Advanced"))]
    tow: Option<TowDoc>,
    /// Not retail: where homing torpedoes aim, ship frame, game axes (x starboard, y forward, z up). When present it wins over the model's `TorpedoHomingPoint` node.
    #[schemars(title = "Torpedo aim point", extend("x-group" = "Advanced"))]
    homing: Option<[f64; 3]>,
    /// Not retail: where boarders cross, ship frame, game axes (x starboard, y forward, z up): the boarding fight's effect plays at each
    /// point, and a base or island is boarded within reach of one. When present it replaces the model's `BoardingEffectPoint` nodes. A
    /// type that `data/boarding.json` lists keeps that table's points, as it keeps the table's crew.
    #[schemars(title = "Boarding points", extend("x-group" = "Advanced"))]
    boarding: Option<Vec<[f64; 3]>>,
    /// Not retail: what a map object of this class is: `"base"`, `"island"`, `"asteroid"`, `"wreck"` or `"other"`
    /// (`scenario::ClassKind`). Default: the class it `extends` says, else its id (`Base_...`, `Island...`, `Asteroid...`,
    /// `..._Wrecked`; PROVISIONAL).
    #[schemars(title = "Scenery kind", extend("x-group" = "Basics"))]
    kind: Option<crate::scenario::SceneryKind>,
    /// Not retail: `true` when a map object of this class belongs to the player its `player` names (a base, an armed asteroid);
    /// `false`: the object ignores `player` and has no owner (NO PLAYER: armed, it never fires) unless a mission's or map script's Setup
    /// Island names one. An armed object whose `kind` is `island` is nobody's either way: it fires on everyone (PROVISIONAL). Default:
    /// the class it `extends` says, else its id (`Base_...`, `Asteroid_..._Armed`; PROVISIONAL).
    #[schemars(title = "Takes an owner", extend("x-group" = "Basics"))]
    takes_owner: Option<bool>,
    /// Not retail: `true` when a map object of this class fires its `guns` (it needs some), takes damage and, unless it is an island,
    /// can be boarded. Default: the class it `extends` says, else its id (what takes an owner, and `Island_...`; PROVISIONAL).
    #[schemars(title = "Armed as scenery", extend("x-group" = "Basics"))]
    armed: Option<bool>,
}

/// Where a value comes from when `ship.json` (or a `guns.json` entry) leaves its key out: the vocabulary of `x-default-from` in the
/// published ship and guns schemas (`authoring::schemas`, docs/data-format.md "Where a missing key comes from").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Derived from the ship's model (`derive::complete`): its layers, hardpoint nodes and geometry.
    Model,
    /// A choice by the ship's race and size (engine effects, sounds, crew posts, explosion and repair effects).
    RaceAndSize,
    /// The PROVISIONAL Navy Cutter numbers of `ShipPhysics`.
    NavyCutter,
    /// The model's node when it has one, else the hull's ends or its vital centre (`tow`, `homing`).
    Hull,
    /// The weapon-panel slot nearest the gun on the generated outline (`shipart.rs`).
    WeaponPanel,
    /// The ship's id (its folder name): the shown name made from it, the HUD icon art named after it, cloaking for a `Submersible`,
    /// what a map object of the class is (`kind`, `takes_owner`, `armed`; an extending class gets its parent's from the overlay).
    ShipId,
    /// The gun's own bullet (`BulletTypeName_Primary`, `GunDoc::into_def`, `link_bullets`): guns only, see `GUN_FILLS`.
    Bullet,
    /// The gun's name (its key in `guns.json`): the icon named after the weapon it names, the shown name made from it. An entry that
    /// `extends` another gets that entry's icon (`extend_entries`). Guns only, see `GUN_FILLS`.
    GunName,
}
impl Fill {
    /// The name in the schema.
    pub fn name(self) -> &'static str {
        match self {
            Fill::Model => "model",
            Fill::RaceAndSize => "race_and_size",
            Fill::NavyCutter => "navy_cutter",
            Fill::Hull => "hull",
            Fill::WeaponPanel => "weapon_panel",
            Fill::ShipId => "ship_id",
            Fill::Bullet => "bullet",
            Fill::GunName => "gun_name",
        }
    }
}
/// The one table of what the engine fills in when a `ship.json` key is left out, by key (a dotted path reaches into an object or the
/// entries of `guns` / `engines`); the same words as the "default" column of docs/data-format.md. A key not listed has a fixed default
/// (`sight`, `ring`, ...) or none. The schema annotations and `authoring::resolved_ship` read it; the filling itself is in
/// `derive::complete` and `try_load_class`.
pub const SHIP_FILLS: &[(&str, Fill)] = &[
    ("core_hp", Fill::Model),
    ("physics", Fill::NavyCutter),
    ("physics.Mass", Fill::NavyCutter),
    ("physics.MaxThrust", Fill::NavyCutter),
    ("physics.MaxSpeed", Fill::NavyCutter),
    ("physics.RotationalFriction", Fill::NavyCutter),
    ("physics.MaxAngularAcceleration", Fill::NavyCutter),
    ("physics.MinExtents", Fill::Model),
    ("physics.MaxExtents", Fill::Model),
    ("physics.CenterOfMass", Fill::Model),
    ("sections", Fill::Model),
    ("guns.pos", Fill::Model),
    ("guns.rot", Fill::Model),
    ("guns.parent_layer", Fill::Model),
    ("guns.bank", Fill::WeaponPanel),
    ("engines", Fill::Model),
    ("engines.pos", Fill::Model),
    ("engines.rot", Fill::Model),
    ("engines.parent_layer", Fill::Model),
    ("engines.fx", Fill::RaceAndSize),
    ("wakes", Fill::Model),
    ("wakes.fx", Fill::RaceAndSize),
    ("flags", Fill::Model),
    ("sphere", Fill::Model),
    ("render_radius", Fill::Model),
    ("crew_posts", Fill::RaceAndSize),
    ("explosion_fx", Fill::RaceAndSize),
    ("repair_fx", Fill::RaceAndSize),
    ("engine_snd", Fill::RaceAndSize),
    ("tow", Fill::Hull),
    ("homing", Fill::Hull),
    ("boarding", Fill::Model),
    ("cloakable", Fill::ShipId),
    ("display_name", Fill::ShipId),
    ("icon", Fill::ShipId),
    ("kind", Fill::ShipId),
    ("takes_owner", Fill::ShipId),
    ("armed", Fill::ShipId),
];
/// PROVISIONAL: what a NEW ship (one that extends no existing ship and has no retail entry of the same id) must state in `ship.json`,
/// dotted. Each of these is a key the loader would otherwise fill in silently (`race` as "", `core_hp` from the model or 100, `points` as
/// 0, `physics` as the Navy Cutter's numbers) with something a playable hull rarely wants, so `--check-mod` asks the author to say it.
/// `race` must also be non-empty: the class's race picks its crew faces and voices, outfits, sails and trails, so an empty one finds none.
/// The loader itself still accepts a file without them; a ship that extends a retail one inherits them. The annotation `x-required-new`
/// on the published ship schema is this list; the same keys keep their `default` / `x-default-from`, which say what the loader uses
/// when they are left out (docs/data-format.md "Where a missing key comes from").
pub const SHIP_REQUIRED_NEW: &[&str] =
    &["race", "core_hp", "points", "physics.Mass", "physics.MaxThrust", "physics.MaxSpeed", "physics.RotationalFriction", "physics.MaxAngularAcceleration"];
/// What fills `key` (a path of [`SHIP_FILLS`]) when `ship.json` leaves it out.
pub fn fill_of(key: &str) -> Option<Fill> {
    SHIP_FILLS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}
/// The crew posts of `ship.json`'s `crew_posts`, in the order of `Class::crew` (the boarding order).
pub const CREW_POSTS: [&str; 8] = ["Gunners", "Captains", "First Mates", "Navigators", "Engineers", "Riggers", "Fighters", "Lookouts"];

/// The schema of `ship.json`.
pub(super) fn schema() -> Value {
    serde_json::to_value(schemars::SchemaGenerator::default().into_root_schema_for::<ShipDoc>()).expect("schema is JSON")
}

/// Not retail: the two ends of a tow, ship frame, game axes (the convention of a gun's `pos`).
#[derive(Deserialize, JsonSchema)]
struct TowDoc {
    /// Where this ship holds the line when it tows another (the tower).
    #[schemars(title = "Towing point")]
    tower: [f64; 3],
    /// Where the line fastens when another ship tows this one (the towee).
    #[schemars(title = "Towed point")]
    towee: [f64; 3],
}

/// PROVISIONAL defaults, about a Navy Cutter's, for a ship that states no physics. Keys are PascalCase (`Mass`, not `mass`).
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
struct ShipPhysics {
    /// Mass (default 4000).
    #[schemars(title = "Mass")]
    mass: f64,
    /// Maximum engine thrust (default 60000).
    #[schemars(title = "Maximum thrust")]
    max_thrust: f64,
    /// Top speed (default 8).
    #[schemars(title = "Top speed")]
    max_speed: f64,
    /// Rotational friction (default 20).
    #[schemars(title = "Rotational friction")]
    rotational_friction: f64,
    /// Maximum angular acceleration (default 3).
    #[schemars(title = "Maximum turn acceleration")]
    max_angular_acceleration: f64,
    /// Collision box minimum corner, up to 3 numbers (x, y, z; missing ones are 0). Default: from the model.
    #[schemars(title = "Collision box minimum")]
    min_extents: Option<Vec<f64>>,
    /// Collision box maximum corner. Default: from the model.
    #[schemars(title = "Collision box maximum")]
    max_extents: Option<Vec<f64>>,
    /// Centre of mass. Default: from the model.
    #[schemars(title = "Centre of mass")]
    center_of_mass: Option<Vec<f64>>,
}
impl Default for ShipPhysics {
    fn default() -> Self {
        Self {
            mass: 4000.0,
            max_thrust: 60000.0,
            max_speed: 8.0,
            rotational_friction: 20.0,
            max_angular_acceleration: 3.0,
            min_extents: None,
            max_extents: None,
            center_of_mass: None,
        }
    }
}

/// One hull section.
#[derive(Deserialize, JsonSchema)]
struct SectionDoc {
    /// The model layer (geometry.json key) this section covers.
    #[schemars(title = "Layer")]
    layer: String,
    /// Material, which picks the damage multiplier.
    #[schemars(title = "Material")]
    material: String,
    /// Hit points of the section.
    #[schemars(title = "Hit points")]
    hp: f64,
    /// Share of the section's damage that also hits the core.
    #[schemars(title = "Share to the core")]
    core_pct: f64,
    /// Losing it sinks the ship.
    #[schemars(title = "Vital to the ship")]
    vital_ship: bool,
    /// Losing it stops the ship.
    #[schemars(title = "Vital to speed")]
    vital_speed: bool,
    /// Losing it stops the ship turning.
    #[schemars(title = "Vital to turning")]
    vital_turn: bool,
    /// Losing it fails a mission that asks for the section (default `false`).
    #[serde(default)]
    #[schemars(title = "Vital to the mission")]
    vital_mission: bool,
    /// Absent in imports that predate it: every section swapped then (default `true`).
    #[serde(default = "yes")]
    #[schemars(title = "Swappable")]
    swappable: bool,
    /// Break-up effect when the section is destroyed.
    #[schemars(title = "Break-up effect")]
    destruct: Option<DestructDoc>,
    /// Debris model and pivot.
    #[schemars(title = "Debris")]
    debris: Option<DebrisDoc>,
    /// Effect played by the debris.
    #[schemars(title = "Debris effect", extend("x-ref" = "effect"))]
    debris_fx: Option<String>,
    /// Layers of the neighbouring sections (empty when absent).
    #[serde(default)]
    #[schemars(title = "Adjacent sections")]
    adjacent: Vec<String>,
    /// Critical hits this section can suffer (empty when absent).
    #[serde(default)]
    #[schemars(title = "Critical hits")]
    criticals: Vec<String>,
}
fn yes() -> bool {
    true
}
/// How a destroyed section breaks up.
#[derive(Deserialize, JsonSchema)]
struct DestructDoc {
    /// Effect name.
    #[schemars(title = "Effect", extend("x-ref" = "effect"))]
    fx: Option<String>,
    /// Seconds after destruction when the effect starts.
    #[schemars(title = "Start (seconds)")]
    start: f64,
    /// Seconds after destruction when the effect ends.
    #[schemars(title = "End (seconds)")]
    end: f64,
    /// Where it plays, ship frame, game axes.
    #[schemars(title = "Point")]
    point: [f64; 3],
}
/// Debris a destroyed section leaves.
#[derive(Deserialize, JsonSchema)]
struct DebrisDoc {
    /// Debris model name.
    #[schemars(title = "Model", extend("x-ref" = "model"))]
    model: String,
    /// Pivot point, ship frame, game axes.
    #[schemars(title = "Pivot")]
    pivot: [f64; 3],
}
/// One gun mount.
#[derive(Deserialize, JsonSchema)]
struct MountDoc {
    /// Position, ship frame, game axes (x starboard, y forward, z up). Default: the model's hardpoint node of the mount's label.
    #[schemars(title = "Position")]
    pos: Option<[f64; 3]>,
    /// Rotation, as a crew node's `rot`. Default: the model's hardpoint node.
    #[schemars(title = "Rotation")]
    rot: Option<[f64; 3]>,
    /// Firing arc in degrees. Required, with no default: each retail mount carries its own arc (15 to 360 in the imported
    /// ships), so the engine has no one value a new mount should start from.
    #[schemars(title = "Firing arc (degrees)")]
    arc_deg: f64,
    /// The gun fitted: a key of `data/weapons/guns.json`.
    #[schemars(title = "Gun", extend("x-ref" = "gun"))]
    gun: String,
    /// Weapon-panel bank: `Bank` and its number (`Bank00`, `Bank1`, ...). Default: the nearest weapon-panel slot.
    #[schemars(title = "Weapon bank")]
    bank: Option<String>,
    /// The section layer the mount sits on (none when absent).
    #[schemars(title = "Section layer")]
    parent_layer: Option<String>,
}
/// One engine port.
#[derive(Deserialize, JsonSchema)]
struct EngineDoc {
    /// Name of the port.
    #[schemars(title = "Name")]
    label: Option<String>,
    /// The section layer it belongs to.
    #[schemars(title = "Section layer")]
    parent_layer: Option<String>,
    /// Position, ship frame, game axes.
    #[schemars(title = "Position")]
    pos: Option<[f64; 3]>,
    /// Rotation; the first number is the yaw about the up axis.
    #[schemars(title = "Rotation")]
    rot: Option<[f64; 3]>,
    /// Exhaust effect.
    #[schemars(title = "Exhaust effect", extend("x-ref" = "effect"))]
    fx: Option<String>,
}
/// One wake emitter.
#[derive(Deserialize, JsonSchema)]
struct WakeDoc {
    /// Position, ship frame, game axes.
    #[schemars(title = "Position")]
    pos: [f64; 3],
    /// Effect name. Default: by the hull's size (`Wake_Light`, `Wake_Medium`, `Wake_Heavy`), as a wake derived from the model gets;
    /// a ship with no model gets no wake for an entry without one.
    #[schemars(title = "Effect", extend("x-ref" = "effect"))]
    fx: Option<String>,
    /// Retail name of the emitter, as for guns and flags (PROVISIONAL: exported, not read by the engine).
    #[allow(dead_code)]
    #[schemars(title = "Name")]
    label: Option<String>,
    /// Rotation, as a crew node's `rot` (PROVISIONAL: exported, not read by the engine).
    #[allow(dead_code)]
    #[schemars(title = "Rotation")]
    rot: Option<[f64; 3]>,
}
/// One flag attachment point.
#[derive(Deserialize, JsonSchema)]
struct FlagDoc {
    /// Name; the pole's ends contain `flag` and `top` / `bot`.
    #[schemars(title = "Name")]
    label: String,
    /// Position, ship frame, game axes.
    #[schemars(title = "Position")]
    pos: [f64; 3],
}
/// A bounding sphere.
#[derive(Deserialize, JsonSchema)]
struct SphereDoc {
    /// Centre, ship frame, game axes.
    #[schemars(title = "Centre")]
    center: [f64; 3],
    /// Radius.
    #[schemars(title = "Radius")]
    radius: f64,
    /// Retail's "Distance to Start Sphere Picking": the camera distance (from the sphere's centre) at which the ship's own sails
    /// are solid. Default: none; the fade then uses 2.5 radii (PROVISIONAL).
    #[serde(default)]
    #[schemars(title = "Solid sails distance")]
    pick_distance: Option<f64>,
}
#[derive(Deserialize)]
struct GeometryDoc {
    aabb: [[f64; 3]; 2],
    tris: Vec<f64>,
}

/// Two spheres merged as the original grows a model's render sphere (#977): the larger is the base; when the other reaches past
/// it, the radius becomes (d + r_small + r_big) / 2 and the centre moves toward the other's by the growth.
fn merge_spheres(a: (DVec3, f64), b: (DVec3, f64)) -> (DVec3, f64) {
    let ((cb, rb), (cs, rs)) = if b.1 > a.1 { (b, a) } else { (a, b) };
    let d = cs.distance(cb);
    if d + rs <= rb {
        return (cb, rb);
    }
    let r = (d + rs + rb) / 2.0;
    (cb + (cs - cb) * ((r - rb) / d), r)
}

/// The render bounding radius from a model (a GLB's JSON) whose `ship.json` states none: each mesh node but the `<A>Damage_<B>`
/// swap meshes, in node order, its vertex box's sphere moved by the node's translation, merged by `merge_spheres`. Rounded to 6
/// decimals as the importer writes it, so an import without the key agrees with one that has it when the two orders agree.
/// PROVISIONAL: the node's rotation and scale are ignored (no shipped ship layer is turned); the importer reads the scene's own
/// order, which differs from the model's for some hulls (Navy Frigate 18.038 from the scene, 17.989 from the model).
fn model_render_radius(doc: &Value) -> Option<f64> {
    let v3 = |v: &Value| DVec3::new(v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0), v[2].as_f64().unwrap_or(0.0));
    let mut out: Option<(DVec3, f64)> = None;
    for n in doc["nodes"].as_array()? {
        let Some(mesh) = n["mesh"].as_u64() else { continue };
        if n["name"].as_str().is_some_and(|s| s.to_lowercase().contains("damage_")) {
            continue;
        }
        let (lo, hi) = doc["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| {
            let a = p["attributes"]["POSITION"].as_u64().map_or(&Value::Null, |i| &doc["accessors"][i as usize]);
            if a["min"].is_array() && a["max"].is_array() { (lo.min(v3(&a["min"])), hi.max(v3(&a["max"]))) } else { (lo, hi) }
        });
        if !lo.cmple(hi).all() {
            continue;
        }
        let layer = ((lo + hi) / 2.0 + v3(&n["translation"]), lo.distance(hi) / 2.0);
        out = Some(out.map_or(layer, |o| merge_spheres(o, layer)));
    }
    out.map(|(_, r)| (r * 1e6).round() / 1e6)
}

pub(super) fn point(v: [f64; 3]) -> Vec3 {
    conv(v[0] as f32, v[1] as f32, v[2] as f32)
}

/// A `rot` triple of a gun (or a crew node) as the node's rotation: yaw about up, then pitch about starboard, then roll about the
/// bow, as the original builds a node's axes (docs/re/gunnery.md "Mount orientation"). An inverted mount under the hull has pitch
/// 180 degrees: it hangs upside down and faces the other way, so a stern mount with yaw 0 faces aft (#706).
pub(crate) fn mount_rotation(rot: [f64; 3]) -> Quat {
    let r = rot.map(|v| v as f32);
    Quat::from_rotation_y(r[0]) * Quat::from_rotation_x(r[1]) * Quat::from_rotation_z(-r[2])
}

fn optional_point(v: Option<&Vec<f64>>) -> Vec3 {
    point(std::array::from_fn(|i| v.and_then(|v| v.get(i)).copied().unwrap_or(0.0)))
}

/// Ship definition and referenced geometry. Public API remains fail-fast like the other required loaders.
pub fn load_class(root: &Path, name: &str, guns: &HashMap<String, GunDef>) -> Class {
    try_load_class(root, name, guns).unwrap_or_else(|e| panic!("{e}"))
}

/// `load_class` that returns the error (it names the file and the field) instead of panicking; used by `--check-mod`.
pub fn try_load_class(root: &Path, name: &str, guns: &HashMap<String, GunDef>) -> Result<Class, String> {
    build(root, name, Some(guns)).map(|(class, _)| class)
}

/// `try_load_class` without the weapon tables: the same checks except that a mount's gun is not looked up. For `--check-mod` when
/// `data/weapons/*.json` do not load, so the ship's own errors still show.
pub fn try_load_class_without_weapons(root: &Path, name: &str) -> Result<Class, String> {
    build(root, name, None).map(|(class, _)| class)
}

/// Where the loader's decision about the two kinds of point that `ship.json` and the model both can give is made: a point's value and
/// where it came from. `tow` and `homing` in `ship.json` win over the model's `TowerPoint` / `ToweePoint` / `TorpedoHomingPoint`
/// nodes, which win over a PROVISIONAL hull-end fallback. Both the loader and `authoring::resolved_ship` read it from here.
pub(super) struct Special {
    pub tow: [(Vec3, resolved::Source); 2],
    pub homing: (Vec3, resolved::Source),
}

/// `nodes`: the model's glTF JSON; `bounds`: the collision box; `hull`: the box of the vital sections.
fn special_points(j: &ShipDoc, nodes: Option<&Value>, bounds: [Vec3; 2], hull: (Vec3, Vec3)) -> Special {
    let node = |kind: &str| nodes?["nodes"].as_array()?.iter().find(|n| n["extras"]["kind"] == kind);
    let node_point = |kind: &str| {
        node(kind).map(|n| {
            (
                Vec3::new(num(&n["translation"][0]), num(&n["translation"][1]), num(&n["translation"][2])),
                resolved::Source::Model { name: n["name"].as_str().unwrap_or_default().to_string() },
            )
        })
    };
    let fallback = |what: &str| resolved::Source::Fallback { rule: what.into() };
    let tow = match &j.tow {
        Some(t) => [(point(t.tower), resolved::Source::json("/tow/tower")), (point(t.towee), resolved::Source::json("/tow/towee"))],
        None => [
            node_point("TowerPoint").unwrap_or((Vec3::new(0.0, 0.0, bounds[1].z), fallback("PROVISIONAL: the hull's forward end"))),
            node_point("ToweePoint").unwrap_or((Vec3::new(0.0, 0.0, bounds[0].z), fallback("PROVISIONAL: the hull's aft end"))),
        ],
    };
    let homing = match j.homing {
        Some(h) => (point(h), resolved::Source::json("/homing")),
        None => node_point("TorpedoHomingPoint").unwrap_or(((hull.0 + hull.1) * 0.5, fallback("PROVISIONAL: the centre of the vital sections"))),
    };
    Special { tow, homing }
}

/// The model a ship is drawn with: its own `glb`, or, when that file is missing, the scenery model its `scene` names
/// (`<scene>.glb` anywhere under `models/`, the lookup a map object's `scene` goes through). The classes of retail's static
/// objects (bases, the volcanoes, the armed asteroids) have no hull model: a map draws them as scenery, so a ship made of one (a mod
/// marks it `skirmish`) would otherwise be invisible.
fn scenery_fallback(root: &Path, glb: String, scene: Option<&str>) -> String {
    if root.join(&glb).is_file() {
        return glb;
    }
    scene.and_then(|s| crate::data::AssetIndex::scan_models(root).remove(&format!("{s}.glb"))).unwrap_or(glb)
}

/// The models of ship `name` whose `ship.json` gives `model`, `geometry` and `scene`, relative to `root`: the one it is drawn with
/// (`scenery_fallback`) and the one its layers and hardpoints are derived from. A class with no model and no geometry of its own (a
/// mod's new base) derives them from the scenery model it is drawn with; one with its own geometry.json (every retail base and
/// volcano) reads only its own folder, so the model's derived defaults do not change it. The loader and `--check-mod` both ask here.
pub(crate) fn ship_models(root: &Path, name: &str, model: Option<&str>, geometry: Option<&str>, scene: Option<&str>) -> (String, String) {
    let own = format!("ships/{}/model.glb", model.unwrap_or(name));
    let drawn = scenery_fallback(root, own.clone(), scene);
    let source = if geometry.is_none() && !root.join(format!("ships/{name}/geometry.json")).is_file() { drawn.clone() } else { own };
    (drawn, source)
}

/// The hit layers ship `name` is built from, and where they come from (for messages): its `geometry.json` (its own folder's, or that of
/// the folder `geometry` names), sorted by layer name; or, for a class with neither, the layers of `facts`, the model `source` its
/// points come from (`ship_models`), in the model's order (docs/modding.md "A ship from a model"). The loader and
/// `authoring::class_geometry` both ask here.
pub(crate) fn hit_layers(root: &Path, name: &str, geometry: Option<&str>, facts: Option<&derive::Facts>, source: &str) -> Result<(Vec<derive::Layer>, String), String> {
    let geo_path = root.join(format!("ships/{}/geometry.json", geometry.unwrap_or(name)));
    match facts {
        Some(f) if geometry.is_none() && !geo_path.is_file() => {
            Ok((f.layers.iter().map(|l| derive::Layer { name: l.name.clone(), aabb: l.aabb, tris: l.tris.clone() }).collect(), format!("{source} (derived)")))
        }
        _ => {
            let doc: BTreeMap<String, GeometryDoc> = read_typed(&geo_path)?;
            Ok((doc.into_iter().map(|(name, g)| derive::Layer { name, aabb: g.aabb, tris: g.tris }).collect(), asset_context(&geo_path)))
        }
    }
}

/// The number of a mount's `bank` as the loader reads it: `BankNN` is NN (any leading `Bank`s dropped, so a bare `3` is 3 too);
/// `None` when no number is left, which the loader takes as bank 0 and `--check-mod` reports.
pub fn bank_number(bank: &str) -> Option<usize> {
    bank.trim_start_matches("Bank").parse().ok()
}

/// Whether a mount's `bank` is written as the format says: `Bank` and digits (`Bank03`).
pub fn bank_well_formed(bank: &str) -> bool {
    bank.strip_prefix("Bank").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) && bank_number(bank).is_some()
}

/// The models of ship `name` (`ship_models`: the one drawn, the one its points come from), that model's bytes and facts, and `j`
/// completed from them (`derive::complete`): what the document leaves out, as the loader fills it in.
fn complete(root: &Path, name: &str, j: &mut ShipDoc) -> (String, String, Vec<u8>, Option<derive::Facts>) {
    let (glb, source) = ship_models(root, name, j.model.as_deref(), j.geometry.as_deref(), j.scene.as_deref());
    let model_bytes = std::fs::read(root.join(&source)).unwrap_or_default();
    let facts = derive::read(&model_bytes);
    if let Some(f) = &facts {
        derive::complete(j, f, root);
    }
    (glb, source, model_bytes, facts)
}

/// Each gun mount of ship `name` whose (merged) `ship.json` is `doc`, in file order: its label and the bank the loader gives it (the
/// one it names, else the weapon-panel slot `derive::complete` picks). Reads the model, renders nothing. Errors are the loader's
/// reading of `doc`.
pub fn effective_banks(root: &Path, name: &str, doc: &serde_json::Value) -> Result<Vec<(String, usize)>, String> {
    let mut j = ShipDoc::deserialize(doc).map_err(|e| format!("ships/{name}/ship.json: {e}"))?;
    complete(root, name, &mut j);
    Ok(j.guns.iter().map(|(label, m)| (label.clone(), m.bank.as_deref().and_then(bank_number).unwrap_or(0))).collect())
}

/// The loader. With `guns` it checks each mount's gun and averages their ranges; without it (`authoring::resolved_ship`) it does
/// neither. Returns what `resolved` needs besides the class.
pub(super) fn build(root: &Path, name: &str, guns: Option<&HashMap<String, GunDef>>) -> Result<(Class, resolved::Parts), String> {
    let path = root.join(format!("ships/{name}/ship.json"));
    let mut j: ShipDoc = read_typed(&path)?;
    let (glb, source, model_bytes, facts) = complete(root, name, &mut j);
    let source = &source;
    let (geometry, geo_context) = hit_layers(root, name, j.geometry.as_deref(), facts.as_ref(), source)?;
    let context = asset_context(&path);
    let sections = j
        .sections
        .iter()
        .map(|(label, s)| {
            let geo =
                geometry.iter().find(|l| l.name == s.layer).ok_or_else(|| format!("{context}: sections.{label}.layer references missing layer {:?} in {geo_context}", s.layer))?;
            if geo.tris.len() % 9 != 0 {
                return Err(format!("{geo_context}: {}.tris must contain a multiple of 9 coordinates, got {}", s.layer, geo.tris.len()));
            }
            let (a, b) = (point(geo.aabb[0]), point(geo.aabb[1]));
            Ok(Section {
                label: label.clone(),
                layer: s.layer.clone(),
                material: s.material.clone(),
                hp: s.hp as f32,
                core_pct: s.core_pct as f32,
                min: a.min(b),
                max: a.max(b),
                vital: s.vital_ship,
                speed: s.vital_speed,
                turn: s.vital_turn,
                mission: s.vital_mission,
                swappable: s.swappable,
                destruct: s.destruct.as_ref().map(|d| Destruct { fx: d.fx.clone(), start: d.start as f32, end: d.end as f32, point: point(d.point) }),
                debris: s.debris.as_ref().map(|d| (d.model.clone(), point(d.pivot))),
                debris_fx: s.debris_fx.clone(),
                criticals: s.criticals.clone(),
                adjacent: s.adjacent.iter().filter_map(|l| j.sections.iter().position(|(_, o)| o.layer == *l)).collect(),
                tris: geo.tris.as_chunks::<9>().0.iter().map(|c| [point([c[0], c[1], c[2]]), point([c[3], c[4], c[5]]), point([c[6], c[7], c[8]])]).collect(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mounts = j
        .guns
        .iter()
        .map(|(label, g)| {
            if guns.is_some_and(|guns| !guns.contains_key(&g.gun)) {
                return Err(format!("{context}: guns.{label}.gun references unknown weapon {:?}", g.gun));
            }
            let (Some(pos), Some(rot)) = (g.pos, g.rot) else {
                return Err(format!("{context}: guns.{label} has no pos/rot and the model has no hardpoint node named {label:?}"));
            };
            Ok(Mount {
                pos: point(pos),
                rot: mount_rotation(rot),
                arc: (g.arc_deg as f32).to_radians(),
                gun: g.gun.clone(),
                bank: g.bank.as_deref().and_then(bank_number).unwrap_or(0),
                parent: g.parent_layer.as_deref().and_then(|l| j.sections.iter().position(|(_, s)| s.layer == l)),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let crew_nodes = crew_nodes::nodes(&j.crew_nodes, &format!("{context}: crew_nodes"))?;
    let layers: Vec<&str> = sections.iter().map(|s| s.layer.as_str()).collect();
    let lamps = lamps::lamps(&j.lights, Some(&layers), &format!("{context}: lights"))?;
    let hull = |f: &dyn Fn(&Section) -> bool| sections.iter().filter(|s| f(s)).fold((Vec3::MAX, Vec3::MIN), |(a, b), s| (a.min(s.min), b.max(s.max)));
    let (hmn, hmx) = hull(&|s| s.vital);
    let (amn, amx) = hull(&|_| true);
    let ph = &j.physics;
    let engage = match guns {
        Some(guns) if !mounts.is_empty() => mounts.iter().map(|m| guns[&m.gun].range[0]).sum::<f32>() / mounts.len() as f32,
        _ => 60.0,
    };
    let bounds = if ph.min_extents.is_some() && ph.max_extents.is_some() {
        let (a, b) = (optional_point(ph.min_extents.as_ref()), optional_point(ph.max_extents.as_ref()));
        [a.min(b), a.max(b)]
    } else {
        [amn, amx]
    };
    let nodes = glb_json(&model_bytes).map(|(doc, _)| doc);
    let node = |kind: &str| nodes.as_ref()?["nodes"].as_array()?.iter().find(|n| n["extras"]["kind"] == kind);
    let translation = |n: &Value| Vec3::new(num(&n["translation"][0]), num(&n["translation"][1]), num(&n["translation"][2]));
    // The cloak's two effect points (MSB 'CloakingEffectPoint' / 'FullyCloakedEffectPoint'): where Cloaking/DeCloaking and the
    // FullyCloaked periscope trail play; the second faces aft (rot_raw is a yaw about the hull's up axis).
    let effect_point = |kind: &str| node(kind).map(|n| (translation(n), Quat::from_rotation_y(num(&n["extras"]["rot_raw"][0]))));
    let cloak_points = effect_point("CloakingEffectPoint").zip(effect_point("FullyCloakedEffectPoint")).map(|(a, b)| [a, b]);
    let hull_bound = sections.iter().map(|s| s.min.abs().max(s.max.abs()).length()).fold(0.0, f32::max);
    let centre = if hmn.x <= hmx.x { (hmn + hmx) / 2.0 } else { (amn + amx) / 2.0 };
    let radius = 0.5 * (amx - amn).x.max((amx - amn).z) + 2.0;
    // The retail hulls spell the pole's two points many ways (Flag_Top, Top_Flag, flag_top, Top_FlagPoint, Flag_Botom ...).
    let flag_at = |end: &str| {
        let flags = j.flags.as_ref()?;
        flags.iter().find(|f| f.label.to_lowercase().contains("flag") && f.label.to_lowercase().contains(end)).map(|f| point(f.pos))
    };
    let flag = flag_at("top").zip(flag_at("bot"));
    let special = special_points(&j, nodes.as_ref(), bounds, (hmn, hmx));
    let parts = resolved::Parts::new(&j, facts.as_ref(), special, source);
    let engines = j
        .engines
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let section = e.parent_layer.as_deref().and_then(|l| sections.iter().position(|s| s.layer == l));
            Some((point(e.pos?), Quat::from_rotation_y(e.rot.map_or(0.0, |r| r[0] as f32)), e.fx?, section))
        })
        .collect();
    use crate::scenario::ClassKind;
    let class = Class {
        kind: ClassKind::keys_over(j.kind, j.takes_owner, j.armed, ClassKind::by_name(name)),
        name: name.into(),
        race: j.race,
        dark_matter: j.engine.as_deref() == Some("Dark Matter"),
        skirmish: j.skirmish,
        glb,
        scene: j.scene,
        mounts,
        sections,
        core_hp: j.core_hp.unwrap_or(100.0) as f32,
        phys: Physics {
            mass: ph.mass as f32,
            thrust: ph.max_thrust as f32,
            max_speed: ph.max_speed as f32,
            rot_friction: ph.rotational_friction as f32,
            max_ang_acc: ph.max_angular_acceleration as f32,
        },
        flag,
        wake: j.wakes.iter().flatten().filter_map(|w| Some((point(w.pos), w.fx.clone()?))).collect(),
        engines,
        explosion_fx: j.explosion_fx,
        engine_snd: std::array::from_fn(|i| j.engine_snd.as_ref().and_then(|v| v.get(i)).cloned().flatten()),
        // PROVISIONAL fallbacks retained for older imports and mods.
        ring: j.ring.unwrap_or(0.65) as f32,
        sight: j.sight.unwrap_or(400.0) as f32,
        repair_fx: j.repair_fx,
        centre,
        radius,
        hull_bound,
        engage,
        cloakable: j.cloakable.unwrap_or_else(|| name.contains("Submersible")),
        cloak_points,
        points: j.points as u32,
        crew_posts: j.crew_posts.as_ref().map_or(0, |v| v.values().sum::<u64>() as u32),
        crew: CREW_POSTS.map(|k| j.crew_posts.as_ref().and_then(|v| v.get(k)).map_or(0, |n| *n as u32)),
        crew_nodes,
        lamps,
        boarding_points: match j.boarding {
            Some(points) => points.into_iter().map(point).collect(),
            None => facts.iter().flat_map(|f| f.points.iter()).filter(|p| p.kind == "BoardingEffectPoint").map(|p| point(p.pos)).collect(),
        },
        display_name: j.display_name,
        icon: j.icon,
        length: ph.max_extents.as_ref().and_then(|v| v.get(1)).zip(ph.min_extents.as_ref().and_then(|v| v.get(1))).map_or((amx - amn).z, |(a, b)| (a - b) as f32),
        bow: -bounds[0].z, // game +y is Bevy -z
        collision_bounds: bounds,
        mass_centre: optional_point(ph.center_of_mass.as_ref()),
        lifeboats: j.lifeboats as u32,
        is_lifeboat: j.is_lifeboat,
        sphere: j.sphere.as_ref().map_or((centre, radius), |s| (point(s.center), s.radius as f32)),
        render_radius: j.render_radius.or_else(|| nodes.as_ref().and_then(model_render_radius)).map_or(radius, |r| r as f32),
        pick_distance: j.sphere.as_ref().and_then(|s| s.pick_distance).map_or(0.0, |d| d as f32),
        // PROVISIONAL hull-end fallbacks for custom models without authored tow/homing nodes (`special_points`).
        tow_points: [parts.special.tow[0].0, parts.special.tow[1].0],
        homing_point: parts.special.homing.0,
    };
    Ok((class, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new(ship: Value, geometry: Value) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!("procyon-typed-ship-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(root.join("ships/Synthetic")).unwrap();
            std::fs::write(root.join("ships/Synthetic/ship.json"), ship.to_string()).unwrap();
            std::fs::write(root.join("ships/Synthetic/geometry.json"), geometry.to_string()).unwrap();
            Self(root)
        }
        fn load(&self) -> Result<Class, String> {
            try_load_class(&self.0, "Synthetic", &HashMap::new())
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn ship() -> Value {
        serde_json::json!({
            "core_hp":100, "physics":{"Mass":10,"MaxThrust":30,"MaxSpeed":10,"RotationalFriction":1,"MaxAngularAcceleration":0.2,"CenterOfMass":[1]},
            "sections":{
                "Z first":{"layer":"Hull","material":"Test","hp":20,"core_pct":0.5,"vital_ship":true,"vital_speed":false,"vital_turn":false},
                "A second":{"layer":"Hull","material":"Test","hp":30,"core_pct":0.5,"vital_ship":false,"vital_speed":false,"vital_turn":false}
            },
            "guns":{}, "engines":[], "ignored_future_field":true
        })
    }
    fn geometry() -> Value {
        serde_json::json!({"Hull":{"aabb":[[-1,-2,-3],[1,2,3]],"tris":[1,2,3,4,5,6,7,8,9]}})
    }
    /// A static object's class (the armed asteroids) has no `model.glb`: it is drawn with the scenery model its `scene` names,
    /// while a ship with its own model, or with no such scenery, keeps its own path.
    #[test]
    fn a_ship_without_a_model_is_drawn_with_its_scenery_model() {
        let mut ship = ship();
        ship["scene"] = "Rock".into();
        let f = Fixture::new(ship, geometry());
        assert_eq!(f.load().unwrap().glb, "ships/Synthetic/model.glb", "no scenery model either: the path stays");
        std::fs::create_dir_all(f.0.join("models/scenery")).unwrap();
        std::fs::write(f.0.join("models/scenery/Rock.glb"), b"x").unwrap();
        assert_eq!(f.load().unwrap().glb, "models/scenery/Rock.glb");
        std::fs::write(f.0.join("ships/Synthetic/model.glb"), b"x").unwrap();
        assert_eq!(f.load().unwrap().glb, "ships/Synthetic/model.glb", "a model of its own wins");
    }

    /// A mod's new base: `ship.json` only (no model.glb, no geometry.json). Its sections' layers and its mounts' places come from the
    /// scenery model its `scene` names, found anywhere under `models/` as a map object's model is; `resolved_ship` sees the same.
    #[test]
    fn a_base_without_model_or_geometry_takes_its_layers_and_hardpoints_from_its_scenery_model() {
        let mut ship = ship();
        ship["scene"] = "MyBase".into();
        ship["sections"] =
            serde_json::json!({"Keep": {"layer": "Bow", "material": "Stone", "hp": 500, "core_pct": 100, "vital_ship": true, "vital_speed": false, "vital_turn": false}});
        ship["guns"] = serde_json::json!({"Gun_A": {"gun": "Gun", "arc_deg": 90}});
        let f = Fixture::new(ship, geometry());
        std::fs::remove_file(f.0.join("ships/Synthetic/geometry.json")).unwrap();
        let load = || try_load_class_without_weapons(&f.0, "Synthetic");
        assert!(load().is_err(), "no model anywhere: nothing gives the layer or the mount's place");
        std::fs::create_dir_all(f.0.join("models/bases")).unwrap();
        std::fs::write(f.0.join("models/bases/MyBase.glb"), derive::tests::model()).unwrap();
        let class = load().unwrap();
        assert_eq!(class.glb, "models/bases/MyBase.glb");
        assert_eq!((class.sections[0].layer.as_str(), class.sections[0].tris.len()), ("Bow", 1), "the layer's hit mesh is the scenery model's");
        assert_eq!(class.mounts[0].pos, point([0.0, 5.0, 1.0]), "the mount stands on the model's hardpoint node");
        let r = resolved::resolved_ship(&f.0, "Synthetic").unwrap();
        assert_eq!(r.model.as_deref(), Some("models/bases/MyBase.glb"));
    }

    #[test]
    fn a_mount_pitched_half_a_turn_faces_the_other_way_upside_down() {
        use std::f64::consts::PI;
        let fwd = |rot| mount_rotation(rot) * Vec3::NEG_Z;
        let up = |rot| mount_rotation(rot) * Vec3::Y;
        // The original's forward (-cos p sin y, cos p cos y, sin p), game axes x starboard, y forward, z up.
        for (yaw, pitch) in [(0.3f32, 0.0f32), (0.3, 0.4), (-1.2, -0.7), (2.0, std::f32::consts::PI)] {
            let (cp, sp, cy, sy) = (bevy::math::ops::cos(pitch), bevy::math::ops::sin(pitch), bevy::math::ops::cos(yaw), bevy::math::ops::sin(yaw));
            let game = conv(-cp * sy, cp * cy, sp);
            assert!(fwd([yaw as f64, pitch as f64, 0.25]).distance(game) < 1e-5, "yaw {yaw} pitch {pitch}");
        }
        // A stern mount (yaw 0, pitch 180) faces aft and hangs upside down; a bow mount (yaw 180, pitch 180) faces forward.
        assert!(fwd([0.0, -PI, 0.0]).distance(Vec3::Z) < 1e-5 && up([0.0, -PI, 0.0]).distance(Vec3::NEG_Y) < 1e-5);
        assert!(fwd([-PI, -PI, 0.0]).distance(Vec3::NEG_Z) < 1e-5 && up([-PI, -PI, 0.0]).distance(Vec3::NEG_Y) < 1e-5);
        // A roll alone keeps the facing.
        assert!(fwd([0.0, 0.0, PI]).distance(Vec3::NEG_Z) < 1e-5);
    }

    #[test]
    fn ordered_maps_keep_first_position_and_last_value_like_json_values() {
        #[derive(Deserialize)]
        struct Labels(#[serde(deserialize_with = "ordered")] Vec<(String, u32)>);
        let Labels(labels) = serde_json::from_str(r#"{"z":1,"a":2,"z":3}"#).unwrap();
        assert_eq!(labels, [("z".into(), 3), ("a".into(), 2)]);
    }
    #[test]
    fn synthetic_ship_preserves_order_axes_and_older_mod_defaults() {
        let f = Fixture::new(ship(), geometry());
        let c = f.load().unwrap();
        assert_eq!(c.sections.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(), ["Z first", "A second"]);
        assert_eq!(c.sections[0].min, Vec3::new(-1.0, -3.0, -2.0));
        assert_eq!(c.sections[0].tris[0], [Vec3::new(1.0, 3.0, -2.0), Vec3::new(4.0, 6.0, -5.0), Vec3::new(7.0, 9.0, -8.0)]);
        assert_eq!(c.mass_centre, Vec3::X, "partial optional physics vectors retain zero-fill");
        assert_eq!((c.ring, c.sight, c.lifeboats, c.is_lifeboat), (0.65, 400.0, 0, false));
        assert_eq!(c.sphere, (c.centre, c.radius));
        assert_eq!(c.pick_distance, 0.0, "no picking distance: the sail fade falls back to the radius");
        assert_eq!(c.collision_bounds, [c.sections[0].min, c.sections[0].max]);
        assert_eq!(c.engine_snd, [None, None, None]);
        assert!(c.sections[0].destruct.is_none() && !c.sections[0].mission && c.sections[0].debris.is_none());
    }
    #[test]
    fn the_spheres_picking_distance_reaches_the_class_and_is_optional() {
        let mut doc = ship();
        doc["sphere"] = serde_json::json!({"center": [0, 0, 1], "radius": 12.0, "pick_distance": 95.0});
        let c = Fixture::new(doc.clone(), geometry()).load().unwrap();
        assert_eq!((c.sphere.1, c.pick_distance), (12.0, 95.0));
        doc["sphere"] = serde_json::json!({"center": [0, 0, 1], "radius": 12.0, "pick_distance": null});
        assert_eq!(Fixture::new(doc, geometry()).load().unwrap().pick_distance, 0.0);
    }
    /// The render sphere (#977): the larger sphere grows toward one that reaches past it and keeps one inside it; a model without
    /// `render_radius` in `ship.json` merges its mesh nodes (not the damage swaps), each moved by its translation.
    #[test]
    fn render_spheres_merge_and_fill_from_the_model() {
        let merged = merge_spheres((DVec3::ZERO, 5.0), (DVec3::new(6.0, 0.0, 0.0), 3.0));
        assert_eq!(merged, (DVec3::new(2.0, 0.0, 0.0), 7.0));
        assert_eq!(merge_spheres((DVec3::new(6.0, 0.0, 0.0), 3.0), (DVec3::ZERO, 5.0)), merged, "the larger is the base");
        assert_eq!(merge_spheres((DVec3::ZERO, 5.0), (DVec3::X, 2.0)), (DVec3::ZERO, 5.0), "inside: unchanged");
        let box_ = |lo: [f64; 3], hi: [f64; 3]| serde_json::json!({"min": lo, "max": hi});
        let meshes: Vec<Value> = (0..3).map(|i| serde_json::json!({"primitives": [{"attributes": {"POSITION": i}}]})).collect();
        let doc = serde_json::json!({
            "nodes": [
                {"name": "S_Layer1", "mesh": 0},
                {"name": "S_Layer2", "mesh": 1, "translation": [6.0, 0.0, 0.0]},
                {"name": "SDamage_Layer1", "mesh": 2},
                {"name": "hardpoints"}
            ],
            "meshes": meshes,
            "accessors": [box_([-3.0, -4.0, 0.0], [3.0, 4.0, 0.0]), box_([0.0, -3.0, 0.0], [0.0, 3.0, 0.0]), box_([-90.0; 3], [90.0; 3])]
        });
        assert_eq!(model_render_radius(&doc), Some(7.0));
        let mut doc = ship();
        assert_eq!(Fixture::new(doc.clone(), geometry()).load().unwrap().render_radius, Fixture::new(ship(), geometry()).load().unwrap().radius, "no model: the radius");
        doc["render_radius"] = serde_json::json!(18.038);
        assert_eq!(Fixture::new(doc, geometry()).load().unwrap().render_radius, 18.038);
    }
    #[test]
    #[ignore = "needs imported assets"]
    fn retail_render_radii_match_the_original() {
        let lib = crate::testutil::lib();
        for (name, want) in [("Ship_Navy_Cutter", 16.427), ("Ship_Navy_Heavy_Escort", 17.490), ("Ship_Navy_ManOWar", 21.549)] {
            let c = lib.classes.iter().find(|c| c.name == name).unwrap();
            assert!((c.render_radius - want).abs() < 0.001, "{name}: {}", c.render_radius);
        }
    }
    #[test]
    fn invalid_ship_reports_file_section_and_field_or_location() {
        let mut missing = ship();
        missing["sections"]["Z first"].as_object_mut().unwrap().remove("hp");
        let error = Fixture::new(missing, geometry()).load().err().unwrap();
        assert!(error.contains("ship.json") && error.contains("Z first") && error.contains("hp"), "{error}");
        let mut wrong = ship();
        wrong["sections"]["Z first"]["hp"] = serde_json::json!("not a number");
        let error = Fixture::new(wrong, geometry()).load().err().unwrap();
        assert!(error.contains("ship.json") && error.contains("Z first") && error.contains("line") && error.contains("column"), "{error}");
    }
    #[test]
    fn geometry_and_weapon_references_fail_with_context_instead_of_index_panics() {
        let mut geo = geometry();
        geo["Hull"]["tris"] = serde_json::json!([1, 2]);
        let error = Fixture::new(ship(), geo).load().err().unwrap();
        assert!(error.contains("geometry.json") && error.contains("Hull.tris") && error.contains("multiple of 9"), "{error}");
        let error = Fixture::new(ship(), serde_json::json!({})).load().err().unwrap();
        assert!(error.contains("sections.Z first.layer") && error.contains("Hull"), "{error}");
        let mut doc = ship();
        doc["guns"]["Test mount"] = serde_json::json!({"pos":[0,0,0],"rot":[0,0,0],"arc_deg":90,"gun":"Missing"});
        let error = Fixture::new(doc, geometry()).load().err().unwrap();
        assert!(error.contains("guns.Test mount.gun") && error.contains("Missing"), "{error}");
    }
    #[test]
    fn crew_nodes_in_ship_json_reach_the_class_and_a_bad_one_names_file_and_field() {
        let mut doc = ship();
        doc["crew_nodes"] = serde_json::json!([{"name": "Crew_Walk_P_0", "pos": [1, 2, 3]}, {"name": "Crew_Post_Captain", "pos": [0, 0, 0], "rot": [0.5, 0, 0]}]);
        let c = Fixture::new(doc.clone(), geometry()).load().unwrap();
        assert_eq!(c.crew_nodes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["Crew_Walk_P_0", "Crew_Post_Captain"]);
        assert_eq!(c.crew_nodes[0].1.translation, Vec3::new(1.0, 3.0, -2.0), "game axes, as a gun's pos");
        assert!(Fixture::new(ship(), geometry()).load().unwrap().crew_nodes.is_empty());
        doc["crew_nodes"][1].as_object_mut().unwrap().remove("pos");
        let error = Fixture::new(doc.clone(), geometry()).load().err().unwrap();
        assert!(error.contains("ship.json") && error.contains("pos"), "{error}");
        doc["crew_nodes"][1] = serde_json::json!({"name": "Crew_Dance_0", "pos": [0, 0, 0]});
        let error = Fixture::new(doc, geometry()).load().err().unwrap();
        assert!(error.contains("ship.json") && error.contains("crew_nodes[1].name") && error.contains("Crew_Dance_0"), "{error}");
    }
    #[test]
    fn a_bad_ship_in_a_mod_is_an_error_naming_the_mods_own_file_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("procyon-badmod-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, m, out) = (dir.join("assets"), dir.join("bad_mod"), dir.join("overlay"));
        for d in ["ships/Synthetic", "data/weapons"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        std::fs::create_dir_all(m.join("ships/Synthetic")).unwrap();
        std::fs::write(base.join("ships/Synthetic/ship.json"), ship().to_string()).unwrap();
        std::fs::write(base.join("ships/Synthetic/geometry.json"), geometry().to_string()).unwrap();
        std::fs::write(base.join("data/weapons/guns.json"), "{}").unwrap();
        std::fs::write(base.join("data/weapons/bullets.json"), "{}").unwrap();
        let mod_file = m.join("ships/Synthetic/ship.json");
        std::fs::write(&mod_file, r#"{"extends": "Synthetic", "crew_nodes": [{"name": "Crew_Bogus_1", "pos": [0, 0, 0]}]}"#).unwrap();
        crate::modding::overlay_into(&base, &[m], &out).unwrap();
        let source = std::fs::canonicalize(&mod_file).unwrap();
        let error = Library::try_load(&out).err().expect("bad data is an Err, not a panic");
        assert!(error.contains("crew_nodes[0].name") && error.contains("Crew_Bogus_1"), "{error}");
        assert!(error.contains(&format!("(source {})", source.display())), "the source is the mod's own file: {error}");
        assert!(!error.contains(&format!("(source {}", out.display())), "{error}");
        // the same mod without the bad entry loads
        std::fs::write(&mod_file, r#"{"extends": "Synthetic", "core_hp": 7}"#).unwrap();
        crate::modding::overlay_into(&base, &[dir.join("bad_mod")], &out).unwrap();
        assert_eq!(Library::try_load(&out).ok().map(|l| l.classes.len()), Some(1));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn tow_and_homing_points_in_ship_json_win_over_the_hull_ends_and_absent_keys_change_nothing() {
        let plain = Fixture::new(ship(), geometry()).load().unwrap();
        let mut doc = ship();
        doc["tow"] = serde_json::json!({"tower": [1, 2, 3], "towee": [4, 5, 6]});
        doc["homing"] = serde_json::json!([7, 8, 9]);
        let c = Fixture::new(doc, geometry()).load().unwrap();
        assert_eq!(c.tow_points, [Vec3::new(1.0, 3.0, -2.0), Vec3::new(4.0, 6.0, -5.0)], "game axes, as a gun's pos");
        assert_eq!(c.homing_point, Vec3::new(7.0, 9.0, -8.0));
        // Only one given: the other keeps its fallback.
        let mut half = ship();
        half["homing"] = serde_json::json!([1, 1, 1]);
        let h = Fixture::new(half, geometry()).load().unwrap();
        assert_eq!(h.tow_points, plain.tow_points);
        assert_ne!(h.homing_point, plain.homing_point);
        // A tow without both ends is an error naming the file.
        let mut bad = ship();
        bad["tow"] = serde_json::json!({"tower": [1, 2, 3]});
        let error = Fixture::new(bad, geometry()).load().err().unwrap();
        assert!(error.contains("ship.json") && error.contains("towee"), "{error}");
    }
    #[test]
    fn a_schema_key_in_ship_json_is_ignored() {
        let mut doc = ship();
        doc["$schema"] = serde_json::json!("https://example.invalid/ship.schema.json");
        assert!(Fixture::new(doc, geometry()).load().is_ok());
    }
    #[test]
    fn missing_file_and_mod_symlink_errors_identify_the_source() {
        let f = Fixture::new(ship(), geometry());
        let path = f.0.join("ships/Synthetic/ship.json");
        std::fs::remove_file(&path).unwrap();
        let error = f.load().err().unwrap();
        assert!(error.contains("ships/Synthetic/ship.json") && error.contains("build_assets"), "{error}");
        #[cfg(unix)]
        {
            let source = f.0.join("broken-mod.json");
            std::fs::write(&source, r#"{"core_hp":"bad"}"#).unwrap();
            std::os::unix::fs::symlink(&source, &path).unwrap();
            let error = f.load().err().unwrap();
            assert!(error.contains("ship.json") && error.contains("broken-mod.json") && error.contains("line"), "{error}");
        }
    }
}
