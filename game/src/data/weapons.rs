//! Typed gun and bullet definitions (`data/weapons/guns.json`, `bullets.json`; layout: docs/data-format.md).
//! Field names and defaults are exactly those the untyped reader had: a field it required is required here (the error names the
//! entry and the field), a field it tolerated (`as_*().unwrap_or`) is tolerated the same way, and unknown fields are allowed.
use super::*;
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

// What the loader uses when a gun or bullet key is left out (or has the wrong type). The published schemas give the same constants
// as the key's `default` (`#[schemars(extend("default" = ...))]`), so the two cannot differ.
/// Ricochet factor at a range whose `*_RicochetFactor` is missing.
const RICOCHET: f64 = 0.0;
/// `SoundVolume` of a gun with a fire sound.
const SOUND_VOLUME: f64 = 1.0;
/// `SoundMaxDistance` of a gun with a fire sound.
const SOUND_DISTANCE: f64 = 600.0;
/// `LobAngle` of a lobbing gun, radians.
const LOB_ANGLE: f64 = 0.785;
/// A bullet's `hitpoints`.
const BULLET_HITPOINTS: f64 = 1.0;
/// `Is PointDefense Gun`, `Is TorpedoLauncher Gun`, `CalculateAccuracyDeviationDuringBurst` and `Is Lobbing Gun`.
const FLAG: bool = false;
/// A gun's `beam` block: `charge`, `duration`, `tick` (seconds), `ramp` (per second), `max_power`, `width` (world units), `color`.
const BEAM_CHARGE: f64 = 1.5;
const BEAM_DURATION: f64 = 3.0;
const BEAM_TICK: f64 = 0.25;
const BEAM_RAMP: f64 = 0.0;
const BEAM_MAX_POWER: f64 = 1.0;
const BEAM_WIDTH: f64 = 0.4;
const BEAM_COLOR: [f64; 3] = [0.5, 1.5, 2.0];
/// A number of a bullet's `blast` or `mine` block (`radius`, `duration`, `sight`, `speed`).
const BLOCK_NUMBER: f64 = 0.0;
/// A gravity charge's `blast.magnitude`: the retail value, for imports made before `magnitude` was exported.
const GRAV_MAGNITUDE: f64 = 40000.0;

/// The keys of a gun entry that name a bullet (a key of `data/weapons/bullets.json`), the ones the loader reads (`GunDoc`):
/// the bullet it fires and the second one it can switch to. `NoBulletType` in the second means none.
pub const BULLET_KEYS: [&str; 2] = ["BulletTypeName_Primary", "BulletTypeName_Secondary"];

/// The gun keys `GunDoc::into_def` fills in when an entry leaves them out, and from what: the `x-default-from` of the published guns
/// schema (`authoring::annotate`), as `SHIP_FILLS` is for ships.
pub const GUN_FILLS: &[(&str, super::Fill)] = &[
    ("Can Be Fired While Cloaked", super::Fill::Bullet),
    ("icon", super::Fill::GunName),
    ("display_name", super::Fill::GunName),
    ("lob_cursor", super::Fill::Bullet),
    ("lob_marker", super::Fill::Bullet),
];

/// The weapon a gun or bullet name stands for (PROVISIONAL name rule, #257): the first of these fragments it contains. Only the
/// defaults of an entry that leaves the data key out read it, and an entry that `extends` another reads its root's name
/// ([`rule_names`]), never its own.
fn name_rule(name: &str) -> Option<&'static str> {
    const ORDER: [&str; 14] =
        ["Harpoon", "GravCharge", "EnergyNet", "Gattling", "ArcturianFire", "NovaMortar", "StarMortar", "StarMine", "Torpedo", "Lancer", "Plasma", "Carronade", "Mortar", "Mine"];
    ORDER.into_iter().find(|n| name.contains(n))
}

/// For each entry of a weapons table (as written, before `extends` is resolved), the name whose rules give its defaults: its own
/// for an entry with no parent, else the one at the end of its `extends` chain. So a variant behaves as its parent whatever its own
/// name. An entry whose chain cannot be resolved keeps its own (the load stops on it anyway).
pub fn rule_names(entries: &serde_json::Map<String, Value>) -> HashMap<String, String> {
    let parent = |n: &str| entries.get(n).and_then(|e| e.get("extends")).and_then(Value::as_str).filter(|p| entries.contains_key(*p));
    entries
        .keys()
        .map(|name| {
            let mut chain = vec![name.as_str()];
            while let Some(p) = parent(chain[chain.len() - 1]).filter(|p| !chain.contains(p)) {
                chain.push(p);
            }
            (name.clone(), chain[chain.len() - 1].to_string())
        })
        .collect()
}

/// The HUD icon a gun's name stands for, the default of its `icon` key: the art of the weapon its name contains (Harpoon,
/// GravCharge, EnergyNet, Gattling, ArcturianFire, NovaMortar, StarMortar, StarMine, Torpedo, Lancer, Plasma, Carronade, in that
/// order; else a cannon), sized by Heavy / Light (else Medium) and Dual for the lancers, plasma guns and carronades that have
/// sized art (`Gun_CannonBall_Med` gives `WeaponBar_GunIcon_Cannon_Medium`).
pub fn default_icon(g: &str) -> String {
    let size = ["Heavy", "Light"].into_iter().find(|s| g.contains(s)).unwrap_or("Medium");
    let dual = if g.contains("Dual") { "Dual_" } else { "" };
    const FIXED: [(&str, &str); 9] = [
        ("Harpoon", "Harpoon"),
        ("GravCharge", "GravityCharge"),
        ("EnergyNet", "EnergyNetLauncher"),
        ("Gattling", "GattlingGun"),
        ("ArcturianFire", "FireLauncher"),
        ("NovaMortar", "NovaMortar"),
        ("StarMortar", "StarMortar"),
        ("StarMine", "StarMine"),
        ("Torpedo", "Torpedo"),
    ];
    let kind = match FIXED.iter().find(|(n, _)| g.contains(n)) {
        Some((_, art)) => art.to_string(),
        None if g.contains("Lancer") => format!("Lancer_{dual}{size}"),
        None if g.contains("Plasma") => format!("PlasmaGun_{dual}{size}"),
        None if g.contains("Carronade") => format!("Carronaid_{}", if size == "Medium" { "Mediuam" } else { size }), // sic: retail typo
        None => format!("Cannon_{size}"),
    };
    format!("WeaponBar_GunIcon_{kind}")
}

/// The name the Arms screen shows for a gun, the default of its `display_name` key: the name without `Gun_`, `_` read as spaces.
pub fn default_display_name(gun: &str) -> String {
    gun.trim_start_matches("Gun_").replace('_', " ")
}

/// The retail lob cursor and marker art of a bullet's payload, the default of a gun's `lob_cursor` and `lob_marker`: none for a mine,
/// else a gravity charge's, a Nova mortar's, or a star mortar's for a blast, the first the payload has; None for a plain shell. Each
/// is the art with a firing solution, then without.
pub fn default_lob_art(payload: &Payload) -> Option<([String; 2], [String; 2])> {
    lob_art(match payload {
        Payload { mine: Some(_), .. } => return None,
        Payload { grav: Some(_), .. } => "GravCharge",
        Payload { nova: true, .. } => "NovaMortar",
        Payload { blast: Some(_), .. } => "StarMortar",
        _ => return None,
    })
}

/// The retail lob cursor and marker of the weapon `kind` (`GravCharge`, `NovaMortar`, `StarMortar`); None for any other.
fn lob_art(kind: &str) -> Option<([String; 2], [String; 2])> {
    let (cursor, marker) = match kind {
        "GravCharge" => ("GravCharge", "GRAVCHARGE"),
        "NovaMortar" => ("NovaMortar", "NOVAMORTAR"),
        "StarMortar" => ("StarMortar", "STARMORTAR"),
        _ => return None,
    };
    const NO: &str = "_HAS_NO_FIRING_SOLUTION";
    let cursor = format!("Cursor_PrimaryShip_SetLobTarget_{cursor}");
    Some(([cursor.clone(), format!("{cursor}{NO}")], [format!("LOBTARGET_{marker}.glb"), format!("LOBTARGET_{marker}{NO}.glb")]))
}

/// A field the original reader took with `as_str()`, `as_f64()`, ... and a default: a missing value or one of the wrong type is `None`.
pub(crate) fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(Value::deserialize(d).ok().and_then(|v| serde_json::from_value(v).ok()))
}

/// A typed block (`beam`, `blast`, `mine`) as the untyped reader took it: an object is the block, any other value none. Its keys are
/// all `lenient`, so no block stops the load.
fn block<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        v @ Value::Object(_) => serde_json::from_value(v).ok(),
        _ => None,
    })
}
/// `travel_snd` as the untyped reader took it: a list starting with a sound name and two numbers (more values are ignored); any other
/// value plays none.
fn travel_block<'de, D: Deserializer<'de>>(d: D) -> Result<Option<TravelSound>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok((|| Some(TravelSound(v.get(0)?.as_str()?.to_string(), v.get(1)?.as_f64()?, v.get(2)?.as_f64()?)))())
}

/// A game-frame point: at least three numbers (more are ignored, as before).
#[derive(Clone, Copy, JsonSchema)]
#[schemars(with = "Vec<f64>")]
struct Point(Vec3);
impl<'de> Deserialize<'de> for Point {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Vec::<f64>::deserialize(d)?;
        match v[..] {
            [x, y, z, ..] => Ok(Point(conv(x as f32, y as f32, z as f32))),
            _ => Err(serde::de::Error::invalid_length(v.len(), &"3 numbers for a point (visual.pivot, visual.muzzles)")),
        }
    }
}

#[derive(Deserialize, JsonSchema)]
struct Visual {
    /// Turret base mesh name.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Base mesh", extend("x-ref" = "model"))]
    base: Option<String>,
    /// Barrel mesh name.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Barrel mesh", extend("x-ref" = "model"))]
    barrel: Option<String>,
    /// Barrel pivot, in the base frame.
    #[schemars(title = "Barrel pivot")]
    pivot: Point,
    /// Muzzle points, in the base frame.
    #[schemars(title = "Muzzles")]
    muzzles: Vec<Point>,
}

/// One entry of `guns.json`.
#[derive(Deserialize, JsonSchema)]
// `x-groups`: the form sections, in order; each key names its own with `x-group`.
#[schemars(extend("x-groups" = ["Basics", "Firing", "Range and accuracy", "Aiming", "Look and sound"]))]
pub(super) struct GunDoc {
    /// Mount size class, e.g. `Medium Mount`, `Heavy  Mount`, `Non-Selectable Special Mount` (whitespace normalised on load).
    #[serde(rename = "Mount Type", default, deserialize_with = "lenient")]
    #[schemars(title = "Mount type", extend("x-group" = "Basics"))]
    mount_type: Option<String>,
    /// Fleet cost in victory points (non-negative integer). Missing: the gun cannot be bought.
    #[serde(rename = "Victory Point Cost", default, deserialize_with = "lenient")]
    #[schemars(title = "Victory point cost", extend("x-group" = "Basics"))]
    points: Option<u32>,
    /// `None` or a race that cannot fit this gun.
    #[serde(rename = "Exclusion Race", default, deserialize_with = "lenient")]
    #[schemars(title = "Excluded race", extend("x-ref" = "race", "x-group" = "Basics"))]
    exclusion: Option<String>,
    /// `true` for a point-defence gun (shoots down torpedoes).
    #[serde(rename = "Is PointDefense Gun", default, deserialize_with = "lenient")]
    #[schemars(title = "Point defence", extend("default" = FLAG, "x-group" = "Basics"))]
    point_defense: Option<bool>,
    /// `true` for a torpedo launcher.
    #[serde(rename = "Is TorpedoLauncher Gun", default, deserialize_with = "lenient")]
    #[schemars(title = "Torpedo launcher", extend("default" = FLAG, "x-group" = "Basics"))]
    torpedo_launcher: Option<bool>,
    /// Shell speed leaving the muzzle.
    #[serde(rename = "MuzzleSpeed")]
    #[schemars(title = "Muzzle speed", extend("x-group" = "Firing"))]
    muzzle: f64,
    /// Seconds between bursts (the reload).
    #[serde(rename = "TimeBetweenBursts")]
    #[schemars(title = "Reload time", extend("x-group" = "Firing"))]
    reload: f64,
    /// Shots per burst.
    #[serde(rename = "BulletsPerBurst")]
    #[schemars(title = "Shots per burst", extend("x-group" = "Firing"))]
    burst: u32,
    /// Seconds between shots inside a burst.
    #[serde(rename = "DuringBurstReloadTime")]
    #[schemars(title = "Time between shots", extend("x-group" = "Firing"))]
    burst_reload: f64,
    /// Whether each shot of a burst gets its own deviation.
    #[serde(rename = "CalculateAccuracyDeviationDuringBurst", default, deserialize_with = "lenient")]
    #[schemars(title = "Deviation per shot", extend("default" = FLAG, "x-group" = "Range and accuracy"))]
    dev_per_shot: Option<bool>,
    /// Effective range.
    #[serde(rename = "EffectiveRange_Range")]
    #[schemars(title = "Effective range", extend("x-group" = "Range and accuracy"))]
    effective_range: f64,
    /// Long range.
    #[serde(rename = "LongRange_Range")]
    #[schemars(title = "Long range", extend("x-group" = "Range and accuracy"))]
    long_range: f64,
    /// Maximum range.
    #[serde(rename = "MaximumRange_Range")]
    #[schemars(title = "Maximum range", extend("x-group" = "Range and accuracy"))]
    maximum_range: f64,
    /// Ricochet factor at effective range (0 when absent).
    #[serde(rename = "EffectiveRange_RicochetFactor", default, deserialize_with = "lenient")]
    #[schemars(title = "Ricochet at effective range", extend("default" = RICOCHET, "x-group" = "Range and accuracy"))]
    effective_ricochet: Option<f64>,
    /// Ricochet factor at long range (0 when absent).
    #[serde(rename = "LongRange_RicochetFactor", default, deserialize_with = "lenient")]
    #[schemars(title = "Ricochet at long range", extend("default" = RICOCHET, "x-group" = "Range and accuracy"))]
    long_ricochet: Option<f64>,
    /// Ricochet factor at maximum range (0 when absent).
    #[serde(rename = "MaximumRange_RicochetFactor", default, deserialize_with = "lenient")]
    #[schemars(title = "Ricochet at maximum range", extend("default" = RICOCHET, "x-group" = "Range and accuracy"))]
    maximum_ricochet: Option<f64>,
    /// Accuracy deviation at effective range.
    #[serde(rename = "EffectiveRange_AccuracyDeviation")]
    #[schemars(title = "Deviation at effective range", extend("x-group" = "Range and accuracy"))]
    effective_deviation: f64,
    /// Accuracy deviation at long range.
    #[serde(rename = "LongRange_AccuracyDeviation")]
    #[schemars(title = "Deviation at long range", extend("x-group" = "Range and accuracy"))]
    long_deviation: f64,
    /// Accuracy deviation at maximum range.
    #[serde(rename = "MaximumRange_AccuracyDeviation")]
    #[schemars(title = "Deviation at maximum range", extend("x-group" = "Range and accuracy"))]
    maximum_deviation: f64,
    /// Whether the shell drops under gravity.
    #[serde(rename = "BulletAffectedByGravity")]
    #[schemars(title = "Affected by gravity", extend("x-group" = "Firing"))]
    gravity: bool,
    /// The shell fired: a key of `data/weapons/bullets.json`.
    #[serde(rename = "BulletTypeName_Primary")]
    #[schemars(title = "Bullet", extend("x-ref" = "bullet", "x-group" = "Basics"))]
    bullet: String,
    /// The second bullet the gun can be switched to (`BulletTypeName_Secondary`): the harpoon guns' grappling harpoon, which carries
    /// the grapple line. A key of `data/weapons/bullets.json`.
    #[serde(rename = "BulletTypeName_Secondary", default, deserialize_with = "lenient")]
    #[schemars(title = "Second bullet", extend("x-ref" = "bullet", "x-group" = "Basics"))]
    secondary: Option<String>,
    /// Turret meshes: `base`, `barrel`, `pivot` and `muzzles` (points in the gun's frame, game axes).
    #[schemars(title = "Turret model", extend("x-group" = "Look and sound"))]
    visual: Visual,
    /// Turret turn rate, radians per second.
    #[serde(rename = "HorizontalRotationSpeed")]
    #[schemars(title = "Turn rate", extend("x-group" = "Aiming"))]
    yaw_speed: f64,
    /// Barrel elevation rate, radians per second.
    #[serde(rename = "VerticalRotationSpeed")]
    #[schemars(title = "Elevation rate", extend("x-group" = "Aiming"))]
    pitch_speed: f64,
    /// Lowest barrel elevation, radians.
    #[serde(rename = "VerticalMinAngle")]
    #[schemars(title = "Lowest elevation", extend("x-group" = "Aiming"))]
    pitch_min: f64,
    /// Highest barrel elevation, radians.
    #[serde(rename = "VerticalMaxAngle")]
    #[schemars(title = "Highest elevation", extend("x-group" = "Aiming"))]
    pitch_max: f64,
    /// Effect played at the muzzle.
    #[serde(rename = "MuzzleFlashEffect", default, deserialize_with = "lenient")]
    #[schemars(title = "Muzzle flash", extend("x-ref" = "effect", "x-group" = "Look and sound"))]
    muzzle_fx: Option<String>,
    /// Fire sound (a beam gun plays it once as the charge starts).
    #[serde(rename = "SoundName", default, deserialize_with = "lenient")]
    #[schemars(title = "Fire sound", extend("x-ref" = "sound", "x-group" = "Look and sound"))]
    sound: Option<String>,
    /// Fire sound volume.
    #[serde(rename = "SoundVolume", default, deserialize_with = "lenient")]
    #[schemars(title = "Fire sound volume", extend("default" = SOUND_VOLUME, "x-group" = "Look and sound"))]
    sound_volume: Option<f64>,
    /// Distance beyond which the fire sound is not heard.
    #[serde(rename = "SoundMaxDistance", default, deserialize_with = "lenient")]
    #[schemars(title = "Fire sound range", extend("default" = SOUND_DISTANCE, "x-group" = "Look and sound"))]
    sound_distance: Option<f64>,
    /// `true` for mortars and gravity charges, which fire on the fixed high arc `LobAngle`.
    #[serde(rename = "Is Lobbing Gun", default, deserialize_with = "lenient")]
    #[schemars(title = "Lobbing gun", extend("default" = FLAG, "x-group" = "Firing"))]
    lobbing: Option<bool>,
    /// Lob arc angle, radians.
    #[serde(rename = "LobAngle", default, deserialize_with = "lenient")]
    #[schemars(title = "Lob angle", extend("default" = LOB_ANGLE, "x-group" = "Firing"))]
    lob_angle: Option<f64>,
    /// `true` for torpedoes and gatlings. Default: from the bullet (`true` for a torpedo or `Bullet_Gattling`).
    #[serde(rename = "Can Be Fired While Cloaked", default, deserialize_with = "lenient")]
    #[schemars(title = "Fires while cloaked", extend("x-group" = "Firing"))]
    cloak_fire: Option<bool>,
    /// Not retail: a beam gun: it charges, then holds a beam that burns the first enemy ship it crosses (docs/modding.md "Beam guns").
    #[serde(default, deserialize_with = "block")]
    #[schemars(title = "Beam", extend("x-group" = "Firing"))]
    beam: Option<BeamDoc>,
    /// Not retail: the weapon-bar and Arms-screen icon, a HUD sprite (`WeaponBar_GunIcon_...`). Default: from the gun's name (the
    /// weapon it names, sized by Heavy / Light and Dual); for an entry that `extends` another, that entry's icon.
    #[serde(default)]
    #[schemars(title = "Icon", extend("x-ref" = "sprite", "x-group" = "Look and sound"))]
    icon: Option<String>,
    /// Not retail: the name the Arms screen shows. Default: the gun's name without `Gun_`, `_` read as spaces.
    #[serde(default)]
    #[schemars(title = "Name", extend("x-group" = "Basics"))]
    display_name: Option<String>,
    /// Not retail: the cursor over the sea while the gun's bank is armed (a lobbing or mine-laying gun): two HUD sprites, with and
    /// without a firing solution. Default: from the gun's bullet, the retail cursor of a gravity charge, a Nova mortar or (any
    /// other blast) a star mortar; none for any other bullet.
    #[serde(default)]
    #[schemars(title = "Lob cursor", extend("x-ref" = "sprite", "x-group" = "Look and sound"))]
    lob_cursor: Option<[String; 2]>,
    /// Not retail: the marker laid on the sea where the armed bank will fire: two models, with and without a firing solution.
    /// Default: from the gun's bullet, like `lob_cursor`.
    #[serde(default)]
    #[schemars(title = "Lob marker", extend("x-ref" = "model", "x-group" = "Look and sound"))]
    lob_marker: Option<[String; 2]>,
}

impl GunDoc {
    /// `name` gives the default of `display_name`, `rule` (its own name, or for a variant its root's, [`rule_names`]) the defaults
    /// of `icon` and of what a gun without the data key is by its name (indirect, grapple).
    pub(super) fn into_def(self, name: &str, rule: &str) -> GunDef {
        let f = |v: f64| v as f32;
        let bullet = self.bullet;
        let named = name_rule(rule);
        GunDef {
            mount_type: self.mount_type.as_deref().map(normal_mount_type),
            points: self.points,
            exclusion: self.exclusion.filter(|s| s != "None"),
            point_defense: self.point_defense.unwrap_or(FLAG),
            torpedo_launcher: self.torpedo_launcher.unwrap_or(FLAG),
            muzzle: f(self.muzzle),
            reload: f(self.reload),
            burst: self.burst,
            burst_reload: f(self.burst_reload),
            dev_per_shot: self.dev_per_shot.unwrap_or(FLAG),
            range: [f(self.effective_range), f(self.long_range), f(self.maximum_range)],
            ricochet: [self.effective_ricochet, self.long_ricochet, self.maximum_ricochet].map(|r| r.unwrap_or(RICOCHET) as f32),
            deviation: [f(self.effective_deviation), f(self.long_deviation), f(self.maximum_deviation)],
            gravity: self.gravity,
            bullet_torpedo: false,
            bullet_mine: false,
            // Without `Is Lobbing Gun`, a mortar, mine or gravity-charge name (PROVISIONAL name rule); `link_bullets` adds a mine bullet.
            indirect: self.lobbing.unwrap_or(matches!(named, Some("GravCharge" | "NovaMortar" | "StarMortar" | "StarMine" | "Mortar" | "Mine"))),
            // Without `BulletTypeName_Secondary`, a harpoon name (PROVISIONAL name rule).
            grapple: self.secondary.as_ref().map_or(named == Some("Harpoon"), |b| b != "NoBulletType"),
            icon: self.icon.unwrap_or_else(|| default_icon(rule)),
            display_name: self.display_name.unwrap_or_else(|| default_display_name(name)),
            lob_cursor: self.lob_cursor,
            lob_marker: self.lob_marker,
            // PROVISIONAL name rule, kept for a gun that leaves the key out (every retail gun writes it): a bullet named like the
            // retail torpedo, or the gatling's.
            cloak_fire: self.cloak_fire.unwrap_or_else(|| bullet.starts_with("Bullet_Torpedo") || bullet == "Bullet_Gattling"),
            bullet,
            secondary: self.secondary.filter(|b| b != "NoBulletType"),
            base: self.visual.base,
            barrel: self.visual.barrel,
            pivot: self.visual.pivot.0,
            muzzles: self.visual.muzzles.iter().map(|p| p.0).collect(),
            yaw_speed: f(self.yaw_speed),
            pitch_speed: f(self.pitch_speed),
            pitch_limits: [f(self.pitch_min), f(self.pitch_max)],
            muzzle_fx: self.muzzle_fx,
            sound: self.sound.filter(|s| !s.is_empty()).map(|s| (s, self.sound_volume.unwrap_or(SOUND_VOLUME) as f32, self.sound_distance.unwrap_or(SOUND_DISTANCE) as f32)),
            lob: self.lobbing.unwrap_or(FLAG).then(|| self.lob_angle.unwrap_or(LOB_ANGLE) as f32),
            beam: self.beam.map(BeamDoc::into_def),
        }
    }
}

/// Not retail: a gun's `beam` block. Every key is optional; a value of the wrong type reads as the default (`color` per number).
#[derive(Deserialize, JsonSchema)]
pub(super) struct BeamDoc {
    /// Seconds of charging before the beam fires (the gun glows at its first muzzle).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Charge time", extend("default" = BEAM_CHARGE))]
    charge: Option<f64>,
    /// Seconds the beam is held; then the gun reloads for `TimeBetweenBursts`.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Beam time", extend("default" = BEAM_DURATION))]
    duration: Option<f64>,
    /// Seconds between damage ticks while the beam is on a ship; each tick deals the bullet's damage (at least 0.02).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Damage tick", extend("default" = BEAM_TICK))]
    tick: Option<f64>,
    /// Damage multiplier gained per second the beam stays on the same ship (1 + `ramp` x seconds).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Power ramp", extend("default" = BEAM_RAMP))]
    ramp: Option<f64>,
    /// The highest damage multiplier the ramp reaches (at least 1).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Maximum power", extend("default" = BEAM_MAX_POWER))]
    max_power: Option<f64>,
    /// Look: the beam's width in world units.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Width", extend("default" = BEAM_WIDTH))]
    width: Option<f64>,
    /// Look: the beam's colour, linear `[r, g, b]` (above 1 blooms).
    #[serde(default)]
    #[schemars(title = "Colour", with = "Option<[f64; 3]>", extend("default" = BEAM_COLOR))]
    color: Value,
}

impl BeamDoc {
    fn into_def(self) -> BeamDef {
        let f = |v: Option<f64>, d: f64| v.unwrap_or(d) as f32;
        BeamDef {
            charge: f(self.charge, BEAM_CHARGE).max(0.0),
            duration: f(self.duration, BEAM_DURATION).max(0.0),
            tick: f(self.tick, BEAM_TICK).max(0.02),
            ramp: f(self.ramp, BEAM_RAMP).max(0.0),
            max_power: f(self.max_power, BEAM_MAX_POWER).max(1.0),
            width: f(self.width, BEAM_WIDTH).max(0.01),
            color: [0, 1, 2].map(|i| self.color[i].as_f64().unwrap_or(BEAM_COLOR[i]) as f32),
        }
    }
}

/// A bullet's `blast` block. A missing number (or one of the wrong type) is 0.
#[derive(Default, Deserialize, JsonSchema)]
pub(super) struct BlastDoc {
    /// The blast sphere's (or gravity well's) final radius.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Radius", extend("default" = BLOCK_NUMBER))]
    radius: Option<f64>,
    /// Seconds the sphere takes to grow (a gravity well: seconds it pulls).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Duration", extend("default" = BLOCK_NUMBER))]
    duration: Option<f64>,
    /// A gravity well's pull at its strongest: read only with `kind` `GravCharge`, default 40000.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Pull strength")]
    magnitude: Option<f64>,
}

/// A bullet's `mine` block. A missing number (or one of the wrong type) is 0.
#[derive(Deserialize, JsonSchema)]
pub(super) struct MineDoc {
    /// Distance within which the mine sees a ship and drifts toward it.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Sight range", extend("default" = BLOCK_NUMBER))]
    sight: Option<f64>,
    /// The speed it drifts at.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Drift speed", extend("default" = BLOCK_NUMBER))]
    speed: Option<f64>,
}

/// A bullet's `travel_snd`: `[sound, volume, max distance]` ([`travel_block`]).
pub(super) struct TravelSound(String, f64, f64);

impl JsonSchema for TravelSound {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "TravelSound".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "array",
            "prefixItems": [
                {"type": "string", "title": "Sound", "x-ref": "sound"},
                {"type": "number", "title": "Volume"},
                {"type": "number", "title": "Range"}
            ],
            "minItems": 3
        })
    }
}

/// One entry of `bullets.json`.
#[derive(Deserialize, JsonSchema)]
// `x-groups`: the form sections, in order; each key names its own with `x-group`.
#[schemars(extend("x-groups" = ["Basics", "Flight", "Payload", "Look and sound"]))]
pub(super) struct BulletDoc {
    /// A torpedo's guided flight: `Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration`. A bullet with it
    /// is a torpedo: it is launched level and leads its target, point defence shoots at it, currents push it and it goes off at the
    /// end of its lifetime.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Torpedo physics", extend("x-group" = "Flight"))]
    physics: Option<serde_json::Map<String, Value>>,
    /// Model of the shell.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Model", extend("x-ref" = "model", "x-group" = "Look and sound"))]
    glb: Option<String>,
    /// Seconds the shell flies before it expires.
    #[schemars(title = "Lifetime", extend("x-group" = "Flight"))]
    lifetime: f64,
    /// Hit points of a shell that can be shot down.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Hit points", extend("default" = BULLET_HITPOINTS, "x-group" = "Basics"))]
    hitpoints: Option<f64>,
    /// Impact sound volume.
    #[schemars(title = "Impact volume", extend("x-group" = "Look and sound"))]
    impact_vol: f64,
    /// Distance beyond which the impact sound is not heard.
    #[schemars(title = "Impact sound range", extend("x-group" = "Look and sound"))]
    impact_max: f64,
    /// Impact sounds by material name: a list of sound names each.
    #[schemars(title = "Impact sounds", extend("x-ref" = "sound", "x-group" = "Look and sound"))]
    impact_snd: HashMap<String, Vec<String>>,
    /// Energy net: a ship it hits is slowed for `duration` seconds, its thrust and top speed times (1 - `dissipated`); nets stack. A
    /// missing number is 0.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Net", extend("x-group" = "Payload"))]
    net: Option<serde_json::Map<String, Value>>,
    /// Effect played where the shell hits.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Hit effect", extend("x-ref" = "effect", "x-group" = "Look and sound"))]
    hit_fx: Option<String>,
    /// Effect carried by the flying shell.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Flight effect", extend("x-ref" = "effect", "x-group" = "Look and sound"))]
    bullet_fx: Option<String>,
    /// Kind of projectile.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Kind", extend("x-group" = "Basics"))]
    kind: Option<String>,
    /// An exploding shell: a blast sphere growing to `radius` over `duration` seconds. With `kind` `GravCharge` (and no `gravity`), a
    /// gravity well of `radius` that pulls everything inside toward its centre for `duration` seconds, `magnitude` at its strongest
    /// (default 40000). Not read with `kind` `NovaMortar`. It combines with `mine`, `gravity` and `net` (#257).
    #[serde(default, deserialize_with = "block")]
    #[schemars(title = "Blast", extend("x-group" = "Payload"))]
    blast: Option<BlastDoc>,
    /// A mine, `sight` and `speed`: it drifts at `speed` toward ships within `sight` and bursts on contact (with its `blast` or
    /// `gravity` too, if it has them).
    #[serde(default, deserialize_with = "block")]
    #[schemars(title = "Mine", extend("x-group" = "Payload"))]
    mine: Option<MineDoc>,
    /// Looping sound of the flying shell: `[name, volume, max distance]`; any other value plays none.
    #[serde(default, deserialize_with = "travel_block")]
    #[schemars(title = "Flight sound", extend("x-group" = "Look and sound"))]
    travel_snd: Option<TravelSound>,
    /// Damage decal size: `Small`, `Medium` or `Large`.
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Damage decal", extend("x-group" = "Look and sound"))]
    decal: Option<String>,
    /// Ricochet sound by material: one sound name each (the game plays it at volume 1, heard up to 600; PROVISIONAL range).
    #[serde(default, deserialize_with = "lenient")]
    #[schemars(title = "Ricochet sounds", extend("x-ref" = "sound", "x-group" = "Look and sound"))]
    ricochet_snd: Option<serde_json::Map<String, Value>>,
    /// Damage by material: `[lower, upper, crit chance, fire chance, initial fire strength]`; more numbers are ignored.
    #[schemars(title = "Damage", extend("x-group" = "Basics"))]
    damage: BTreeMap<String, Vec<f64>>,
    /// Not retail: how the shell splits in flight, one entry per separation, each going off once (#257). Missing: none, except
    /// for `kind` `NovaMortar` (the original's one split, at the top of the arc into five `Bullet_NovaMortar_Secondary`); an empty
    /// list: none. A value of the wrong type stops the load.
    #[serde(default)]
    #[schemars(title = "Cluster", extend("x-group" = "Payload"))]
    cluster: Option<Vec<SeparationDoc>>,
    /// Not retail: the player may set the shell off early by clicking its bank's icon while it flies (#257): it bursts where it is,
    /// as a lobbed shell landing (its impact sound and effect, then its `blast` or gravity well; a plain shell does no damage). Only
    /// the player's own command ship's shells, fired by its guns (not a separation's children). A value of the wrong type stops the
    /// load.
    #[serde(default)]
    #[schemars(title = "Detonate on click", extend("default" = false, "x-group" = "Payload"))]
    detonate: Option<bool>,
    /// Not retail: a gravity well where the shell bursts, as a gravity charge's (#257): it pulls everything within `radius` toward its
    /// centre for `duration` seconds, `magnitude` at its strongest. With it, a `blast` block is a blast whatever the `kind`. A value of
    /// the wrong type stops the load.
    #[serde(default)]
    #[schemars(title = "Gravity well", extend("x-group" = "Payload"))]
    gravity: Option<GravityDoc>,
    /// Not retail: a repair shell (#257): hit points it restores to the struck section of a friendly ship (its own side's or an
    /// ally's), by the six materials of `damage` (another key stops the load): `[lower, upper]`, one roll rounded to whole points, never above the section's maximum; a
    /// destroyed section stays down. On any ship it does no damage: on a hostile hull it is only spent (its impact sound and effect),
    /// as on a friendly one, with no net and no burst there. Elsewhere it acts as its other keys say. Computer captains never fire a
    /// gun whose bullet repairs. A value of the wrong type stops the load.
    #[serde(default)]
    #[schemars(title = "Repair", extend("x-group" = "Payload"))]
    repair: Option<BTreeMap<String, Vec<f64>>>,
}

/// Not retail: a bullet's `gravity` block (#257). Read strictly.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GravityDoc {
    /// The well's radius.
    #[schemars(title = "Radius")]
    radius: f64,
    /// Seconds it pulls.
    #[schemars(title = "Duration")]
    duration: f64,
    /// Its pull at its strongest (half the radius out).
    #[serde(default)]
    #[schemars(title = "Pull strength", extend("default" = GRAV_MAGNITUDE))]
    magnitude: Option<f64>,
}

/// The most separations a bullet's `cluster` list may hold (each shell keeps one bit per separation that went off).
pub const MAX_SEPARATIONS: usize = 32;
/// The most children one separation spawns.
pub const MAX_CHILDREN: u32 = 64;
/// A `cluster` entry's defaults.
const SEPARATION_COUNT: u32 = 1;
const SEPARATION_NUMBER: f64 = 0.0;

/// Not retail: one entry of a bullet's `cluster` list, a separation (`Separation`). Read strictly: a value of the wrong type or out
/// of range stops the load, naming the bullet.
#[derive(Deserialize, JsonSchema)]
pub(super) struct SeparationDoc {
    /// The children's bullet, a key of `bullets.json`: any bullet, so a child may carry its own blast, net, gravity well or cluster.
    #[schemars(title = "Child bullet", extend("x-ref" = "bullet"))]
    bullet: String,
    /// How many children (1 to 64).
    #[serde(default)]
    #[schemars(title = "Children", extend("default" = SEPARATION_COUNT))]
    count: Option<u32>,
    /// The spread between the children, radians (`shape`).
    #[serde(default)]
    #[schemars(title = "Spread angle", extend("default" = SEPARATION_NUMBER))]
    angle: Option<f64>,
    /// The spread's pattern: `square` (the first child straight on, four at the corners `angle` off in yaw and pitch, the next four
    /// at twice the angle, ...), `fan` (level, evenly from `angle` to one side to `angle` to the other) or `ring` (the first child
    /// straight on, the others evenly round a ring `angle` off).
    #[serde(default)]
    #[schemars(title = "Spread shape", extend("default" = "square"))]
    shape: Option<Spread>,
    /// How far from the parent the children appear, each along its own direction.
    #[serde(default)]
    #[schemars(title = "Offset", extend("default" = SEPARATION_NUMBER))]
    offset: Option<f64>,
    /// When it goes off: `"apex"` (the top of the arc), `{"time": seconds}` (of flight) or `{"distance": d}` (within `d` of the
    /// point a lobbed shell was aimed at; a shell fired straight has none and never goes off this way).
    #[serde(default)]
    #[schemars(title = "When", extend("default" = "apex"))]
    at: Option<SplitAt>,
    /// The parent flies on (and may separate again); otherwise it is gone.
    #[serde(default)]
    #[schemars(title = "Keep parent", extend("default" = false))]
    keep_parent: Option<bool>,
    /// Effect where it separates (`""`: none). Default the original's.
    #[serde(default)]
    #[schemars(title = "Effect", extend("x-ref" = "effect", "default" = crate::data::SEPARATION_EFFECT))]
    effect: Option<String>,
    /// Sound where it separates, once per separation (`""`: none). Default the original's.
    #[serde(default)]
    #[schemars(title = "Sound", extend("x-ref" = "sound", "default" = crate::data::SEPARATION_SOUND.0))]
    sound: Option<String>,
    /// The sound's volume.
    #[serde(default)]
    #[schemars(title = "Sound volume", extend("default" = crate::data::SEPARATION_SOUND.1))]
    sound_volume: Option<f64>,
    /// Distance beyond which the sound is not heard.
    #[serde(default)]
    #[schemars(title = "Sound range", extend("default" = crate::data::SEPARATION_SOUND.2))]
    sound_range: Option<f64>,
    /// Where the children fly: `path` (on along the parent's path), `down` (straight down at the parent's speed), `target` (in a
    /// straight line at the firing ship's target, at the parent's speed, no gravity) or `lob` (on an arc to the firing ship's
    /// target). Without a target, or with no arc that reaches it, they fly on along the path.
    #[serde(default)]
    #[schemars(title = "Aim", extend("default" = "path"))]
    aim: Option<ClusterAim>,
    /// The player may set this separation off early, by clicking the firing bank's icon while the shell flies (only the player's
    /// own command ship's shells, fired by its guns).
    #[serde(default)]
    #[schemars(title = "Manual", extend("default" = false))]
    manual: Option<bool>,
}

impl SeparationDoc {
    fn into_def(self, at: usize) -> Result<Separation, String> {
        let number = |what: &str, v: Option<f64>, d: f64| match v.unwrap_or(d) {
            x if x.is_finite() && x >= 0.0 => Ok(x as f32),
            x => Err(format!("cluster[{at}].{what} must be a number of at least 0, not {x}")),
        };
        let count = self.count.unwrap_or(SEPARATION_COUNT);
        if !(1..=MAX_CHILDREN).contains(&count) {
            return Err(format!("cluster[{at}].count must be 1 to {MAX_CHILDREN}, not {count}"));
        }
        let when = match self.at.unwrap_or(SplitAt::Apex) {
            SplitAt::Time(t) => SplitAt::Time(number("at.time", Some(t.into()), 0.0)?),
            SplitAt::Distance(d) => SplitAt::Distance(number("at.distance", Some(d.into()), 0.0)?),
            SplitAt::Apex => SplitAt::Apex,
        };
        let (sound, volume, range) = crate::data::SEPARATION_SOUND;
        Ok(Separation {
            bullet: self.bullet,
            count,
            angle: number("angle", self.angle, SEPARATION_NUMBER)?,
            shape: self.shape.unwrap_or(Spread::Square),
            offset: number("offset", self.offset, SEPARATION_NUMBER)?,
            at: when,
            keep_parent: self.keep_parent.unwrap_or(false),
            effect: Some(self.effect.unwrap_or_else(|| crate::data::SEPARATION_EFFECT.into())).filter(|e| !e.is_empty()),
            sound: Some(self.sound.unwrap_or_else(|| sound.into()))
                .filter(|s| !s.is_empty())
                .map(|s| (s, self.sound_volume.map_or(volume, |v| v as f32), self.sound_range.map_or(range, |r| r as f32))),
            aim: self.aim.unwrap_or(ClusterAim::Path),
            manual: self.manual.unwrap_or(false),
        })
    }
}

impl BulletDoc {
    /// `name` appears in the errors; `rule` (its own name, or for a variant its root's, [`rule_names`]) gives what a bullet without
    /// the data key is by its name (a torpedo, a mine, its lob art).
    pub(super) fn into_def(self, name: &str, rule: &str) -> Result<BulletDef, String> {
        let named = name_rule(rule);
        let physics = self
            .physics
            .map(|p| {
                let get = |key: &str| p.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN) as f32;
                let physics = Physics {
                    mass: get("Mass"),
                    thrust: get("MaxThrust"),
                    max_speed: get("MaxSpeed"),
                    rot_friction: get("RotationalFriction"),
                    max_ang_acc: get("MaxAngularAcceleration"),
                };
                let ok = [physics.mass, physics.thrust, physics.max_speed, physics.max_ang_acc].iter().all(|v| v.is_finite() && *v > 0.0)
                    && physics.rot_friction.is_finite()
                    && physics.rot_friction >= 0.0;
                ok.then_some(physics).ok_or_else(|| {
                    format!("bullet {name:?}: invalid physics (Mass, MaxThrust, MaxSpeed and MaxAngularAcceleration must be positive numbers, RotationalFriction not negative)")
                })
            })
            .transpose()?;
        // Mod bullets may omit materials: missing ones deal no damage instead of panicking in `shells`.
        let mut damage: HashMap<String, [f32; 5]> = crate::combat::MATERIALS.iter().map(|m| (m.to_string(), [0.0; 5])).collect();
        for (material, d) in &self.damage {
            let Some(&[a, b, c, e, f]) = d.get(..5).map(|s| <&[f64; 5]>::try_from(s).unwrap()) else {
                return Err(format!("bullet {name:?}: damage.{material} needs 5 numbers, got {}", d.len()));
            };
            damage.insert(material.clone(), [a, b, c, e, f].map(|v| v as f32));
        }
        let payload = payload(name, self.kind.as_deref().unwrap_or(""), self.blast, self.mine, self.gravity)?;
        let repair = self
            .repair
            .map(|table| {
                table
                    .into_iter()
                    .map(|(material, r)| match r[..] {
                        _ if !crate::combat::MATERIALS.contains(&material.as_str()) => {
                            Err(format!("bullet {name:?}: repair.{material} is not a material ({})", crate::combat::MATERIALS.join(", ")))
                        }
                        [lo, hi] if lo.is_finite() && hi.is_finite() && 0.0 <= lo && lo <= hi => Ok((material, [lo as f32, hi as f32])),
                        _ => Err(format!("bullet {name:?}: repair.{material} must be [lower, upper], 0 <= lower <= upper, not {r:?}")),
                    })
                    .collect::<Result<HashMap<_, _>, _>>()
            })
            .transpose()?;
        let cluster = match self.cluster {
            Some(list) if list.len() > MAX_SEPARATIONS => return Err(format!("bullet {name:?}: cluster has {} separations, at most {MAX_SEPARATIONS}", list.len())),
            Some(list) => list.into_iter().enumerate().map(|(i, c)| c.into_def(i)).collect::<Result<_, _>>().map_err(|e| format!("bullet {name:?}: {e}"))?,
            // The Nova mortar splits as the original's does.
            None if payload.nova => vec![Separation::nova()],
            None => vec![],
        };
        Ok(BulletDef {
            physics,
            glb: self.glb,
            lifetime: self.lifetime as f32,
            hitpoints: self.hitpoints.unwrap_or(BULLET_HITPOINTS) as f32,
            impact_vol: self.impact_vol as f32,
            impact_max: self.impact_max as f32,
            impact_snd: self.impact_snd,
            // Without `physics`, a name starting like the retail torpedo's (PROVISIONAL name rule).
            torpedo: physics.is_some() || rule.starts_with("Bullet_Torpedo"),
            // Without a `mine` block, a mine name (PROVISIONAL name rule): the crew is silent when it is fired.
            mine: payload.mine.is_some() || matches!(named, Some("StarMine" | "Mine")),
            // The payload's art, else (a payload with none) what a gravity charge, Nova or star mortar name gives.
            lob_art: default_lob_art(&payload).or_else(|| named.and_then(lob_art)),
            net: self.net.map(|n| (n.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32, n.get("dissipated").and_then(Value::as_f64).unwrap_or(0.0) as f32)),
            hit_fx: self.hit_fx,
            bullet_fx: self.bullet_fx,
            payload,
            travel_snd: self.travel_snd.map(|TravelSound(name, volume, range)| (name, volume as f32, range as f32)),
            decal: self.decal.and_then(|d| ["Small", "Medium", "Large"].iter().position(|x| *x == d)).map(|i| i as u8),
            ricochet_snd: self.ricochet_snd.map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            damage,
            cluster,
            detonate: self.detonate.unwrap_or(false),
            repair,
        })
    }
}

/// A bullet's payload from its `kind` and its `blast`, `mine` and `gravity` blocks: every block acts (#257 step 5). The `blast` block is
/// a gravity well with `kind` `GravCharge` and no `gravity` block (the original's data), is not read with `kind` `NovaMortar`, and is a
/// blast otherwise; with `mine`, `kind` is not read (as before). Every retail bullet has one block at most, so it resolves to one payload, exactly as before (PROVISIONAL: the
/// order the parts of a combined payload act in is ours: mine, then on the burst a blast sphere, then a gravity well).
fn payload(name: &str, kind: &str, blast: Option<BlastDoc>, mine: Option<MineDoc>, gravity: Option<GravityDoc>) -> Result<Payload, String> {
    // A mine's `kind` is not read, as before.
    let kind = if mine.is_some() { "" } else { kind };
    let n = |v: Option<f64>| v.unwrap_or(BLOCK_NUMBER) as f32;
    // The original's gravity charge: its `blast` block is the well (missing: all 0).
    let charge = kind == "GravCharge" && gravity.is_none();
    let grav = match gravity {
        Some(g) => {
            let magnitude = g.magnitude.unwrap_or(GRAV_MAGNITUDE);
            if ![g.radius, g.duration, magnitude].iter().all(|v| v.is_finite() && *v >= 0.0) {
                return Err(format!("bullet {name:?}: gravity radius, duration and magnitude must be numbers of at least 0"));
            }
            Some(GravDef { radius: g.radius as f32, duration: g.duration as f32, magnitude: magnitude as f32 })
        }
        None if charge => {
            let bl = blast.as_ref();
            let magnitude = bl.and_then(|b| b.magnitude).unwrap_or(GRAV_MAGNITUDE) as f32;
            Some(GravDef { radius: n(bl.and_then(|b| b.radius)), duration: n(bl.and_then(|b| b.duration)), magnitude })
        }
        None => None,
    };
    Ok(Payload {
        blast: blast.filter(|_| !charge && kind != "NovaMortar").map(|bl| BlastDef { radius: n(bl.radius), duration: n(bl.duration) }),
        grav,
        mine: mine.map(|m| MineDef { sight: n(m.sight), speed: n(m.speed) }),
        nova: kind == "NovaMortar",
    })
}

/// A `Mount Type` as the loader keeps it: runs of whitespace read as one space (`Heavy  Mount` is `Heavy Mount`).
pub fn normal_mount_type(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a gun of mount type `mount_type` is part of the ship: a `Non-Selectable ...` mount, whose bank the Arms screen shows but
/// never offers another gun for.
pub fn is_fixed_mount(mount_type: &str) -> bool {
    mount_type.contains("Non-Selectable")
}

/// A mount type in a word, as the Arms screen labels a bank: `Heavy`, `Medium`, `Light`, `Fixed` (a [`is_fixed_mount`] one), or empty
/// for any other text.
pub fn mount_class(mount_type: &str) -> &'static str {
    if is_fixed_mount(mount_type) {
        return "Fixed";
    }
    ["Heavy", "Medium", "Light"].into_iter().find(|k| mount_type.contains(k)).unwrap_or("")
}

/// What the Arms screen makes of a gun from its `guns.json` entry, as the loader reads the two keys it looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GunMount {
    /// `Mount Type`, whitespace normalised ([`normal_mount_type`]); `None` when the entry has none (or not a string).
    pub mount_type: Option<String>,
    /// [`mount_class`] of the mount type (empty without one).
    pub class: &'static str,
    /// `Is PointDefense Gun`: fires by itself at torpedoes and mines; it has no bank on the Arms screen and is never offered.
    pub point_defense: bool,
    /// A stock gun of this kind can be swapped on the Arms screen: not a fixed mount and not point defence. A bank's replacement must
    /// then have a `Victory Point Cost`, an `Exclusion Race` other than the ship's, and the same mount type text (a gun without a
    /// mount type: the same name once `_Light`, `_Med`, `_Medium` or `_Heavy` is dropped; PROVISIONAL).
    pub swappable: bool,
}

/// The [`GunMount`] of a gun's `guns.json` entry (merged, and with its `extends` resolved).
pub fn gun_mount(entry: &Value) -> GunMount {
    let mount_type = entry["Mount Type"].as_str().map(normal_mount_type);
    let point_defense = entry["Is PointDefense Gun"].as_bool().unwrap_or(FLAG);
    let fixed = mount_type.as_deref().is_some_and(is_fixed_mount);
    GunMount { class: mount_type.as_deref().map_or("", mount_class), mount_type, point_defense, swappable: !fixed && !point_defense }
}

/// A gun entry with no parent as a def; its name gives the defaults of `icon`, `display_name` and the name rules. What comes from
/// the gun's bullet is filled by [`link_bullets`]. Errors name the entry and the field.
pub fn gun_from_value(name: &str, v: Value) -> Result<GunDef, String> {
    gun_from_entry(name, name, v)
}

/// [`gun_from_value`] for an entry whose name-rule defaults come from `rule` ([`rule_names`]: a variant's root).
pub fn gun_from_entry(name: &str, rule: &str, v: Value) -> Result<GunDef, String> {
    let doc: GunDoc = serde_json::from_value(v).map_err(|e| format!("gun {name:?}: {e}"))?;
    Ok(doc.into_def(name, rule))
}

/// A bullet entry with no parent as a def (its name gives the name-rule defaults and appears in the errors).
pub fn bullet_from_value(name: &str, v: Value) -> Result<BulletDef, String> {
    bullet_from_entry(name, name, v)
}

/// [`bullet_from_value`] for an entry whose name-rule defaults come from `rule` ([`rule_names`]).
pub fn bullet_from_entry(name: &str, rule: &str, v: Value) -> Result<BulletDef, String> {
    let doc: BulletDoc = serde_json::from_value(v).map_err(|e| format!("bullet {name:?}: {e}"))?;
    doc.into_def(name, rule)
}

/// What each gun takes from its bullet (`BulletTypeName_Primary`), once both tables are read: whether it fires torpedoes or mines,
/// whether it lays mines (then it is indirect), and the defaults of `lob_cursor` and `lob_marker` (`BulletDef::lob_art`). A gun
/// whose bullet is missing keeps its own.
pub fn link_bullets(guns: &mut HashMap<String, GunDef>, bullets: &HashMap<String, BulletDef>) {
    for g in guns.values_mut() {
        let Some(b) = bullets.get(&g.bullet) else { continue };
        g.bullet_torpedo = b.torpedo;
        g.bullet_mine = b.mine;
        g.indirect |= b.payload.mine.is_some();
        let art = b.lob_art.clone();
        if g.lob_cursor.is_none() {
            g.lob_cursor = art.clone().map(|a| a.0);
        }
        if g.lob_marker.is_none() {
            g.lob_marker = art.map(|a| a.1);
        }
    }
}

/// The schema of `data/weapons/guns.json`: an object of gun entries by name. Mods merge this file key by key, so a mod entry that only
/// changes some keys of a retail gun is valid. (`authoring::schemas` publishes these schemas without `required`.)
pub(super) fn guns_schema() -> Value {
    table_schema::<GunDoc>("guns.json")
}
/// The schema of `data/weapons/bullets.json` (see `guns_schema`).
pub(super) fn bullets_schema() -> Value {
    table_schema::<BulletDoc>("bullets.json")
}
/// A file of entries by name, each an entry `T` (and `$schema`).
pub(super) fn table_schema<T: JsonSchema>(title: &str) -> Value {
    let mut v = serde_json::to_value(schemars::SchemaGenerator::default().into_root_schema_for::<T>()).expect("schema is JSON");
    let entry = serde_json::json!({"type": "object", "additionalProperties": {"$ref": "#/$defs/entry"}, "properties": {"$schema": {"type": "string"}}});
    let mut file = entry;
    file["title"] = title.into();
    file["$schema"] = v["$schema"].take();
    let mut defs = v.get("$defs").cloned().unwrap_or_else(|| serde_json::json!({}));
    v.as_object_mut().expect("object").remove("$schema");
    v.as_object_mut().expect("object").remove("$defs");
    defs["entry"] = v;
    file["$defs"] = defs;
    file
}

/// Lays every entry of a weapons table (`guns.json` or `bullets.json`, the merged object of entries by name) that says
/// `"extends": "<other entry>"` over that entry of the same table, as an `extends` file is laid over its parent (`modding::extend`:
/// objects merge key by key, arrays and scalars replace, then the entry's `set` pointers apply; `extends` and `set` are dropped).
/// Chains resolve from their end. It runs on the whole merged table, after every mod's file is merged in, so the parent may come from
/// the base or any mod, and a later mod's change to the parent reaches the child. Returns `(entry, why)` for each entry that cannot be
/// resolved (an unknown parent, a circle, an `extends` that is not a string); those are left as written. What a variant leaves out
/// that its name would give comes from its root's name instead ([`rule_names`]).
pub fn extend_entries(entries: &mut serde_json::Map<String, Value>) -> Vec<(String, String)> {
    fn resolve(name: &str, written: &serde_json::Map<String, Value>, done: &mut HashMap<String, Result<Value, String>>, chain: &mut Vec<String>) -> Result<Value, String> {
        if let Some(r) = done.get(name) {
            return r.clone();
        }
        let entry = &written[name];
        let Some(parent) = entry.get("extends") else { return Ok(entry.clone()) };
        let result = match parent.as_str() {
            None => Err(format!("`extends` must be the name of another entry, not {parent}")),
            Some(p) if p == name || chain.iter().any(|c| c == p) => Err(format!("`extends` goes round in a circle through '{p}'")),
            Some(p) if !written.contains_key(p) => Err(format!("extends unknown entry '{p}'")),
            Some(p) => {
                chain.push(name.to_string());
                let base = resolve(p, written, done, chain);
                chain.pop();
                match base {
                    Ok(base) => crate::modding::extend(base, entry, "", None).map(|(v, _)| v).map_err(|e| format!("extends '{p}': {e}")),
                    Err(e) => Err(format!("extends '{p}', which cannot be resolved: {e}")),
                }
            }
        };
        done.insert(name.to_string(), result.clone());
        result
    }
    let written = entries.clone();
    let (mut done, mut problems) = (HashMap::new(), vec![]);
    for (name, entry) in entries.iter_mut().filter(|(_, v)| v.get("extends").is_some()) {
        match resolve(name, &written, &mut done, &mut vec![]) {
            Ok(v) => *entry = v,
            Err(e) => problems.push((name.clone(), e)),
        }
    }
    problems
}

/// The gun table, relative to the asset root.
pub const GUNS: &str = "data/weapons/guns.json";
/// The bullet table, relative to the asset root.
pub const BULLETS: &str = "data/weapons/bullets.json";
/// The files (relative to the asset root, `/` separators) whose entries may `extends` another entry of the same file
/// ([`extend_entries`]): the one list, read by the loader ([`try_load_weapons`]) and by `authoring::read_resolved` /
/// `authoring::resolve_doc` through [`resolve_entries`].
pub const ENTRY_EXTENDS: &[&str] = &[GUNS, BULLETS];

/// The merged file `rel` (`/` separators) as the loader reads its entries: for a file of [`ENTRY_EXTENDS`], `$schema` (an editor
/// hint, `docs/modding.md` "JSON schemas", not an entry) dropped and every entry's `extends` resolved ([`extend_entries`], whose
/// problems it returns; those entries stay as written). Any other file, or one that is no object, is left alone.
pub fn resolve_entries(rel: &str, doc: &mut serde_json::Map<String, Value>) -> Vec<(String, String)> {
    if !ENTRY_EXTENDS.contains(&rel) {
        return vec![];
    }
    doc.shift_remove("$schema");
    extend_entries(doc)
}

/// The weapons table `rel` of `root` (a JSON object of named entries) read through the typed path; errors name the file.
fn table<T>(root: &std::path::Path, rel: &str, entry: fn(&str, &str, Value) -> Result<T, String>) -> Result<HashMap<String, T>, String> {
    let path = &root.join(rel);
    let mut entries: serde_json::Map<String, Value> = load(path).map_err(|e| e.to_string())?;
    let source = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let rules = rule_names(&entries);
    if let Some((name, why)) = resolve_entries(rel, &mut entries).into_iter().next() {
        return Err(format!("{} (source {}): entry {name:?} {why}", path.display(), source.display()));
    }
    entries.into_iter().map(|(name, v)| entry(&name, &rules[&name], v).map(|t| (name, t)).map_err(|e| format!("{} (source {}): {e}", path.display(), source.display()))).collect()
}

/// Every gun and bullet definition (`data/weapons/*.json`), shared by all ships.
pub fn try_load_weapons(root: &std::path::Path) -> Result<(HashMap<String, GunDef>, HashMap<String, BulletDef>), String> {
    let (mut guns, bullets) = (table(root, GUNS, gun_from_entry)?, table(root, BULLETS, bullet_from_entry)?);
    check_clusters(&bullets).map_err(|e| format!("{}: {e}", root.join(BULLETS).display()))?;
    link_bullets(&mut guns, &bullets);
    Ok((guns, bullets))
}

/// Every `cluster` child is a bullet of the table, and no bullet splits, through its children, into itself (its shells would
/// multiply without end). Errors name the bullet.
pub fn check_clusters(bullets: &HashMap<String, BulletDef>) -> Result<(), String> {
    let mut names: Vec<&String> = bullets.keys().collect();
    names.sort();
    for name in names {
        // Walk the children from `name`; meeting it again is a circle.
        let (mut todo, mut seen) = (vec![name.as_str()], std::collections::HashSet::new());
        while let Some(b) = todo.pop() {
            for c in &bullets[b].cluster {
                if !bullets.contains_key(&c.bullet) {
                    return Err(format!("bullet {b:?}: cluster child {:?} is not in data/weapons/bullets.json", c.bullet));
                }
                if c.bullet == *name {
                    return Err(format!("bullet {name:?}: its cluster children split into it again (a circle)"));
                }
                if seen.insert(c.bullet.as_str()) {
                    todo.push(&c.bullet);
                }
            }
        }
    }
    Ok(())
}

/// Ships fit only guns that exist and fire only bullets that exist: a mod that renames or omits an entry gets this error,
/// naming the ship, the gun and the missing name, instead of an index panic in combat. `mounts`: (ship, gun) pairs.
pub fn check_weapon_refs<'a>(mounts: impl IntoIterator<Item = (&'a str, &'a str)>, guns: &HashMap<String, GunDef>, bullets: &HashMap<String, BulletDef>) -> Result<(), String> {
    for (ship, gun_name) in mounts {
        let gun = guns.get(gun_name).ok_or_else(|| format!("ship {ship}: a mount fits gun {gun_name:?}, which is not in data/weapons/guns.json"))?;
        if !bullets.contains_key(&gun.bullet) {
            return Err(format!("ship {ship}: gun {gun_name:?} fires bullet {:?}, which is not in data/weapons/bullets.json", gun.bullet));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn gun() -> Value {
        json!({
            "MuzzleSpeed": 900, "TimeBetweenBursts": 2.5, "BulletsPerBurst": 3, "DuringBurstReloadTime": 0.2,
            "EffectiveRange_Range": 100, "LongRange_Range": 200, "MaximumRange_Range": 300,
            "EffectiveRange_AccuracyDeviation": 0.01, "LongRange_AccuracyDeviation": 0.02, "MaximumRange_AccuracyDeviation": 0.03,
            "BulletAffectedByGravity": true, "BulletTypeName_Primary": "Bullet_Torpedo",
            "visual": {"pivot": [1, 2, 3], "muzzles": [[0, 1, 0], [0, 2, 0]]},
            "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 2, "VerticalMinAngle": -0.1, "VerticalMaxAngle": 0.5
        })
    }
    fn bullet() -> Value {
        json!({"lifetime": 4, "impact_vol": 1, "impact_max": 2, "impact_snd": {"Wood": ["a", "b"]}, "damage": {"Wood": [1, 2, 0, 0, 0, 9]}})
    }
    fn both(name: &str, g: &Value) {
        let old = super::super::legacy::gun_def(name, g);
        assert_eq!(gun_from_value(name, g.clone()).unwrap(), old, "{g}");
    }

    #[test]
    fn a_minimal_gun_gets_every_default_and_matches_the_untyped_reader() {
        let g = gun_from_value("Gun_Torpedo", gun()).unwrap();
        assert_eq!((g.burst, g.muzzle, g.points, g.exclusion, g.sound, g.lob), (3, 900.0, None, None, None, None));
        assert!(g.cloak_fire, "torpedoes fire cloaked unless the gun says otherwise");
        assert_eq!((g.icon.as_str(), g.display_name.as_str(), &g.lob_cursor), ("WeaponBar_GunIcon_Torpedo", "Torpedo", &None), "named by the gun");
        assert_eq!(g.ricochet, [0.0; 3]);
        assert_eq!(g.pivot, conv(1.0, 2.0, 3.0));
        both("Gun_Torpedo", &gun());
        let mut odd = gun();
        odd["Mount Type"] = json!("  Heavy   Port ");
        odd["Victory Point Cost"] = json!("not a number");
        odd["Exclusion Race"] = json!("None");
        odd["SoundName"] = json!("");
        odd["SoundVolume"] = json!("loud");
        odd["Is Lobbing Gun"] = json!(true);
        odd["Can Be Fired While Cloaked"] = json!(false);
        odd["LongRange_RicochetFactor"] = json!(0.5);
        odd["beam"] = json!({"charge": 2});
        odd["icon"] = json!("WeaponBar_GunIcon_Mod");
        odd["display_name"] = json!("Mod mortar");
        odd["lob_cursor"] = json!(["A", "B"]);
        both("Gun_Mortar", &odd);
        odd["SoundName"] = json!("Fire");
        both("Gun_Cannon", &odd);
        assert_eq!(gun_from_value("Gun_Cannon", odd).unwrap().sound, Some(("Fire".into(), 1.0, 600.0)));
    }

    /// The tables `guns` and `bullets` loaded as the game loads them (`extends` resolved, name rules from each entry's root).
    fn load_tables(tag: &str, guns: Value, bullets: Value) -> (HashMap<String, GunDef>, HashMap<String, BulletDef>) {
        let dir = std::env::temp_dir().join(format!("procyon-weapons-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data/weapons")).unwrap();
        std::fs::write(dir.join("data/weapons/guns.json"), guns.to_string()).unwrap();
        std::fs::write(dir.join("data/weapons/bullets.json"), bullets.to_string()).unwrap();
        let loaded = try_load_weapons(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        loaded
    }
    fn with(base: Value, extra: Value) -> Value {
        let mut v = base;
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        v
    }

    /// #257: a gun's behaviour comes from its data and its bullet's; the name decides only for an entry with no parent that leaves
    /// the key out (today's rule).
    #[test]
    fn data_keys_decide_and_a_parentless_entry_without_them_keeps_its_name_rule() {
        let physics = json!({"Mass": 1, "MaxThrust": 1, "MaxSpeed": 1, "RotationalFriction": 0, "MaxAngularAcceleration": 1});
        let bullets = json!({
            "Bullet_Spark": with(bullet(), json!({"physics": physics})),
            "Bullet_Torpedo_Old": bullet(),
            "Bullet_Plain": bullet(),
            "Bullet_Pop": with(bullet(), json!({"mine": {"sight": 1, "speed": 2}})),
            "Bullet_Mine_Old": bullet(),
            "Bullet_Well": with(bullet(), json!({"kind": "GravCharge", "blast": {"radius": 1, "duration": 1}})),
            "Bullet_StarMortar_Old": bullet(),
        });
        let fires = |b: &str, extra: Value| with(with(gun(), json!({"BulletTypeName_Primary": b})), extra);
        let guns = json!({
            "Gun_Spark": fires("Bullet_Spark", json!({})),
            "Gun_OldTorpedo": fires("Bullet_Torpedo_Old", json!({})),
            "Gun_Plain": fires("Bullet_Plain", json!({})),
            "Gun_Layer": fires("Bullet_Pop", json!({})),
            "Gun_Caller": fires("Bullet_Mine_Old", json!({})),
            "Gun_Well": fires("Bullet_Well", json!({})),
            "Gun_Drawn": fires("Bullet_Well", json!({"lob_cursor": ["Mine_A", "Mine_B"]})),
            "Gun_Mortar_Old": fires("Bullet_StarMortar_Old", json!({})),
            "Gun_Mortar_Flat": fires("Bullet_Plain", json!({"Is Lobbing Gun": false})),
            "Gun_Lob": fires("Bullet_Plain", json!({"Is Lobbing Gun": true})),
            "Gun_Harpoon_Old": fires("Bullet_Plain", json!({})),
            "Gun_Harpoon_None": fires("Bullet_Plain", json!({"BulletTypeName_Secondary": "NoBulletType"})),
            "Gun_Hook": fires("Bullet_Plain", json!({"BulletTypeName_Secondary": "Bullet_Plain"})),
            "Gun_Lost": fires("Bullet_Missing", json!({})),
        });
        let (g, b) = load_tables("rules", guns, bullets);
        // a torpedo: `physics`, or without it a `Bullet_Torpedo...` name
        assert!(b["Bullet_Spark"].torpedo && b["Bullet_Torpedo_Old"].torpedo && !b["Bullet_Plain"].torpedo);
        assert!(g["Gun_Spark"].bullet_torpedo && g["Gun_OldTorpedo"].bullet_torpedo && !g["Gun_Plain"].bullet_torpedo);
        // a mine: the `mine` block (it lays mines, so it is indirect), or without it a mine name (the crew's silence only)
        assert!(g["Gun_Layer"].bullet_mine && g["Gun_Layer"].indirect);
        assert!(g["Gun_Caller"].bullet_mine && !g["Gun_Caller"].indirect && !g["Gun_Plain"].bullet_mine);
        // indirect: `Is Lobbing Gun`, or without it a mortar / mine / gravity-charge gun name
        assert!(g["Gun_Lob"].indirect && g["Gun_Mortar_Old"].indirect && !g["Gun_Mortar_Flat"].indirect && !g["Gun_Plain"].indirect);
        // grapple: a second bullet, or without the key a harpoon name
        assert!(g["Gun_Hook"].grapple && g["Gun_Harpoon_Old"].grapple && !g["Gun_Harpoon_None"].grapple && !g["Gun_Plain"].grapple);
        // lob art: the payload's, else a gravity / Nova / star mortar bullet name's; a key wins, the other keeps its default
        assert_eq!(g["Gun_Well"].lob_cursor.as_ref().unwrap()[0], "Cursor_PrimaryShip_SetLobTarget_GravCharge");
        assert_eq!(g["Gun_Well"].lob_marker.as_ref().unwrap()[1], "LOBTARGET_GRAVCHARGE_HAS_NO_FIRING_SOLUTION.glb");
        assert_eq!(g["Gun_Mortar_Old"].lob_cursor.as_ref().unwrap()[0], "Cursor_PrimaryShip_SetLobTarget_StarMortar");
        assert!(g["Gun_Plain"].lob_cursor.is_none() && g["Gun_Spark"].lob_marker.is_none());
        assert_eq!((g["Gun_Drawn"].lob_cursor.as_ref().unwrap()[1].as_str(), g["Gun_Drawn"].lob_marker.as_ref().unwrap()[0].as_str()), ("Mine_B", "LOBTARGET_GRAVCHARGE.glb"));
        assert!(!g["Gun_Lost"].bullet_torpedo && g["Gun_Lost"].lob_cursor.is_none(), "a missing bullet (check_weapon_refs reports it) gives nothing");
    }

    /// #257: an entry that extends another behaves as its parent whatever its own name: its name rules (icon, indirect, grapple,
    /// torpedo, mine) are its root's. Its shown name stays its own.
    #[test]
    fn a_variant_follows_its_parent_never_its_own_name() {
        let bullets = json!({
            "Bullet_Torpedo_Old": bullet(),
            "Bullet_Shot": {"extends": "Bullet_Torpedo_Old"},
            "Bullet_Plain": bullet(),
            "Bullet_Torpedo_Fake": {"extends": "Bullet_Plain"},
            "Bullet_Mine_Fake": {"extends": "Bullet_Plain"},
        });
        let guns = json!({
            "Gun_NovaMortar": gun(),
            "Gun_Spark": {"extends": "Gun_NovaMortar"},
            "Gun_Lancer_Heavy_Spark": {"extends": "Gun_Spark"},
            "Gun_Drawn": {"extends": "Gun_NovaMortar", "icon": "WeaponBar_GunIcon_Mine"},
            "Gun_Lancer_Light": {"extends": "Gun_Drawn"},
            "Gun_Lancer_Heavy_Own": {"extends": "Gun_Drawn", "unset": ["/icon"]},
            "Gun_Cannon": with(gun(), json!({"BulletTypeName_Primary": "Bullet_Plain"})),
            "Gun_Mortar_Harpoon_Fake": {"extends": "Gun_Cannon"},
            "Gun_Harpoon": with(gun(), json!({"BulletTypeName_Primary": "Bullet_Plain"})),
            "Gun_Hook": {"extends": "Gun_Harpoon"},
        });
        let (g, b) = load_tables("variants", guns, bullets);
        let nova = "WeaponBar_GunIcon_NovaMortar";
        assert_eq!((g["Gun_Spark"].icon.as_str(), g["Gun_Spark"].display_name.as_str()), (nova, "Spark"), "the parent's icon, its own name");
        assert!(g["Gun_Spark"].indirect && g["Gun_Lancer_Heavy_Spark"].indirect, "a Nova mortar, through a chain");
        assert_eq!(g["Gun_Lancer_Heavy_Spark"].icon, nova);
        assert_eq!(g["Gun_Lancer_Light"].icon, "WeaponBar_GunIcon_Mine", "a parent's own key is inherited like any other");
        assert_eq!(g["Gun_Lancer_Heavy_Own"].icon, nova, "unset: what the root's name gives");
        let fake = &g["Gun_Mortar_Harpoon_Fake"];
        assert!(!fake.indirect && !fake.grapple && fake.icon == "WeaponBar_GunIcon_Cannon_Medium", "a misleading name changes nothing");
        assert!(g["Gun_Hook"].grapple && g["Gun_Hook"].icon == "WeaponBar_GunIcon_Harpoon", "a harpoon by its parent's name");
        assert!(b["Bullet_Shot"].torpedo, "a torpedo by its parent's name");
        assert!(!b["Bullet_Torpedo_Fake"].torpedo && !b["Bullet_Mine_Fake"].mine, "not by its own");
    }

    #[test]
    fn a_gun_missing_a_required_field_names_the_gun_and_the_field() {
        let mut g = gun();
        g.as_object_mut().unwrap().remove("MuzzleSpeed");
        let e = gun_from_value("Gun_Mod", g).unwrap_err();
        assert!(e.contains("Gun_Mod") && e.contains("MuzzleSpeed"), "{e}");
        let mut g = gun();
        g["visual"]["pivot"] = json!([1, 2]);
        let e = gun_from_value("Gun_Mod", g).unwrap_err();
        assert!(e.contains("Gun_Mod") && e.contains("pivot"), "{e}");
        // the engine's own keys are read strictly: a wrong shape is an error, not the default art
        for (key, bad) in [("lob_cursor", json!("Cursor_Spark")), ("lob_marker", json!(["only one"])), ("icon", json!(3)), ("display_name", json!(["x"]))] {
            let mut g = gun();
            g[key] = bad;
            let e = gun_from_value("Gun_Mod", g).unwrap_err();
            assert!(e.contains("Gun_Mod"), "{key}: {e}");
        }
    }

    #[test]
    fn bullets_default_like_the_untyped_reader_and_report_bad_entries_by_name() {
        let old = super::super::legacy::bullet_def("Bullet_Mod", &bullet());
        let b = bullet_from_value("Bullet_Mod", bullet()).unwrap();
        assert_eq!(b, old);
        assert_eq!((b.hitpoints, b.damage["Wood"], b.damage["Stone"], b.payload), (1.0, [1.0, 2.0, 0.0, 0.0, 0.0], [0.0; 5], Payload::default()));
        let mut bad = bullet();
        bad["damage"]["Wood"] = json!([1, 2]);
        let e = bullet_from_value("Bullet_Mod", bad).unwrap_err();
        assert!(e.contains("Bullet_Mod") && e.contains("damage.Wood"), "{e}");
        let mut bad = bullet();
        bad["physics"] = json!({"Mass": 1});
        let e = bullet_from_value("Bullet_Mod", bad).unwrap_err();
        assert!(e.contains("Bullet_Mod") && e.contains("physics"), "{e}");
        let mut bad = bullet();
        bad.as_object_mut().unwrap().remove("lifetime");
        assert!(bullet_from_value("Bullet_Mod", bad).unwrap_err().contains("lifetime"));
    }

    /// `beam`, `blast`, `mine` and `travel_snd` are typed (#257 step 3) but read exactly as the untyped reader read them: a value of
    /// the wrong shape or type is tolerated the same way (format 1 is frozen), never a load error.
    #[test]
    fn typed_blocks_read_every_value_as_the_untyped_reader_did() {
        for extra in [
            json!({"blast": {"radius": 30, "duration": 1.5}}),
            json!({"blast": {}}),
            json!({"kind": "GravCharge", "blast": {"radius": 80, "duration": 6, "magnitude": 5000}}),
            json!({"kind": "GravCharge"}),
            json!({"kind": "GravCharge", "blast": {"radius": null, "magnitude": "strong"}}),
            json!({"mine": {}}),
            json!({"blast": {"radius": "big"}}),
            json!({"blast": 5}),
            json!({"mine": {"sight": [1]}}),
            json!({"travel_snd": ["Loop", 1, 50.5]}),
            json!({"travel_snd": ["Loop", 1]}),
            json!({"travel_snd": ["Loop", 1, 50, 2]}),
            json!({"travel_snd": "Loop"}),
            json!({"travel_snd": []}),
            json!({"blast": null, "mine": null, "travel_snd": null}),
        ] {
            let b = with(bullet(), extra.clone());
            assert_eq!(bullet_from_value("Bullet_Mod", b.clone()).unwrap(), super::super::legacy::bullet_def("Bullet_Mod", &b), "{extra}");
        }
        let b = bullet_from_value("Bullet_Mod", with(bullet(), json!({"travel_snd": ["Loop", 1, 50.5]}))).unwrap();
        assert_eq!(b.travel_snd, Some(("Loop".into(), 1.0, 50.5)));
        for beam in [
            json!({}),
            json!({"charge": 2, "tick": 0, "max_power": 0.5, "color": [1, 2, 3]}),
            json!(null),
            json!({"charge": "slow", "color": [1, 2]}),
            json!({"color": [1, 2, 3, 4]}),
            json!({"color": "red"}),
            json!(true),
        ] {
            both("Gun_Beam", &with(gun(), json!({"beam": beam})));
        }
    }

    #[test]
    fn a_ship_fitting_a_missing_gun_or_bullet_gets_an_error_naming_ship_and_entry() {
        let guns: HashMap<_, _> = [("Gun_A".to_string(), gun_from_value("Gun_A", gun()).unwrap())].into();
        let bullets: HashMap<_, _> = HashMap::new();
        let e = check_weapon_refs([("Ship_Mod", "Gun_Missing")], &guns, &bullets).unwrap_err();
        assert!(e.contains("Ship_Mod") && e.contains("Gun_Missing"), "{e}");
        let e = check_weapon_refs([("Ship_Mod", "Gun_A")], &guns, &bullets).unwrap_err();
        assert!(e.contains("Ship_Mod") && e.contains("Gun_A") && e.contains("Bullet_Torpedo"), "{e}");
        let bullets: HashMap<_, _> = [("Bullet_Torpedo".to_string(), bullet_from_value("Bullet_Torpedo", bullet()).unwrap())].into();
        assert!(check_weapon_refs([("Ship_Mod", "Gun_A")], &guns, &bullets).is_ok());
    }

    #[test]
    fn a_broken_weapons_file_is_reported_with_its_path_and_the_entry() {
        let dir = std::env::temp_dir().join(format!("procyon-weapons-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data/weapons")).unwrap();
        std::fs::write(dir.join("data/weapons/bullets.json"), json!({"Bullet_Ok": bullet()}).to_string()).unwrap();
        std::fs::write(dir.join("data/weapons/guns.json"), "Gun_X: not json").unwrap();
        let e = try_load_weapons(&dir).err().unwrap();
        assert!(e.contains("guns.json") && e.contains("line 1"), "{e}");
        std::fs::write(dir.join("data/weapons/guns.json"), json!({"Gun_X": {"MuzzleSpeed": "fast"}}).to_string()).unwrap();
        let e = try_load_weapons(&dir).err().unwrap();
        assert!(e.contains("guns.json") && e.contains("Gun_X"), "{e}");
        std::fs::write(dir.join("data/weapons/guns.json"), json!({"Gun_X": gun()}).to_string()).unwrap();
        let (guns, bullets) = try_load_weapons(&dir).unwrap();
        assert!(guns.contains_key("Gun_X") && bullets.contains_key("Bullet_Ok"));
        // an entry that extends another is read whole; one that extends nothing known stops the load, naming both
        std::fs::write(dir.join("data/weapons/guns.json"), json!({"Gun_X": gun(), "Gun_Y": {"extends": "Gun_X", "MuzzleSpeed": 5}}).to_string()).unwrap();
        let (guns, _) = try_load_weapons(&dir).unwrap();
        assert_eq!((guns["Gun_Y"].muzzle, guns["Gun_Y"].bullet.as_str()), (5.0, "Bullet_Torpedo"));
        std::fs::write(dir.join("data/weapons/guns.json"), json!({"Gun_X": gun(), "Gun_Y": {"extends": "Gun_Nope"}}).to_string()).unwrap();
        let e = try_load_weapons(&dir).err().unwrap();
        assert!(e.contains("guns.json") && e.contains("Gun_Y") && e.contains("extends unknown entry 'Gun_Nope'"), "{e}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_entry_extends_another_entry_of_its_table_like_a_file_extends_its_parent() {
        let mut table = json!({
            "A": {"MuzzleSpeed": 1, "visual": {"pivot": [1, 2, 3], "muzzles": [[0, 1, 0], [0, 2, 0]]}, "SoundName": "a"},
            "B": {"extends": "A", "visual": {"pivot": [9, 9, 9]}, "set": {"/visual/muzzles/1": [5, 5, 5]}},
            "C": {"extends": "B", "MuzzleSpeed": 3},
            "Quiet": {"extends": "A", "unset": ["/SoundName"]},
            "Lost": {"extends": "Nowhere"},
            "Loop1": {"extends": "Loop2"}, "Loop2": {"extends": "Loop1"},
            "Self": {"extends": "Self"},
            "Odd": {"extends": 4},
            "Child_Of_Lost": {"extends": "Lost"}
        });
        let problems = extend_entries(table.as_object_mut().unwrap());
        // objects merge key by key, arrays replace, `set` reaches inside them, `extends` and `set` are dropped; a chain resolves from its end
        assert_eq!(table["B"], json!({"MuzzleSpeed": 1, "visual": {"pivot": [9, 9, 9], "muzzles": [[0, 1, 0], [5, 5, 5]]}, "SoundName": "a"}));
        assert_eq!(table["C"], json!({"MuzzleSpeed": 3, "visual": {"pivot": [9, 9, 9], "muzzles": [[0, 1, 0], [5, 5, 5]]}, "SoundName": "a"}));
        assert_eq!(table["A"]["visual"]["pivot"], json!([1, 2, 3]), "the parent is unchanged");
        assert!(table["Quiet"].get("SoundName").is_none() && table["Quiet"].get("unset").is_none() && table["A"]["SoundName"] == "a", "`unset` drops an inherited key");
        let why = |n: &str| problems.iter().find(|(e, _)| e == n).map(|(_, w)| w.as_str()).unwrap_or_else(|| panic!("{n}: {problems:?}"));
        assert_eq!(why("Lost"), "extends unknown entry 'Nowhere'");
        assert!(why("Loop1").contains("circle") && why("Loop2").contains("circle") && why("Self").contains("circle"), "{problems:?}");
        assert!(why("Odd").contains("must be the name"), "{problems:?}");
        assert!(why("Child_Of_Lost").contains("extends 'Lost'"), "{problems:?}");
        assert_eq!(problems.len(), 6, "{problems:?}");
        assert_eq!(table["Lost"], json!({"extends": "Nowhere"}), "an entry that cannot be resolved stays as written");
    }

    /// Not retail: a bullet's `cluster` list (#257), read strictly; without it a Nova mortar splits as the original's does.
    #[test]
    fn a_cluster_list_reads_with_its_defaults_and_a_nova_gets_the_originals() {
        let with = |c: Value| {
            let mut b = bullet();
            b["cluster"] = c;
            bullet_from_value("Bullet_Grape", b)
        };
        assert_eq!(bullet_from_value("Bullet_Plain", bullet()).unwrap().cluster, [], "missing: none");
        let mut nova = bullet();
        nova["kind"] = json!("NovaMortar");
        assert_eq!(bullet_from_value("Bullet_X", nova.clone()).unwrap().cluster, [Separation::nova()], "a Nova mortar's default");
        nova["cluster"] = json!([]);
        assert_eq!(bullet_from_value("Bullet_X", nova).unwrap().cluster, [], "an empty list: none, even for a Nova");
        let c = with(json!([{"bullet": "Bullet_Ball"}])).unwrap().cluster;
        let (sound, volume, range) = crate::data::SEPARATION_SOUND;
        let want = Separation {
            bullet: "Bullet_Ball".into(),
            count: 1,
            angle: 0.0,
            shape: Spread::Square,
            offset: 0.0,
            at: SplitAt::Apex,
            keep_parent: false,
            effect: Some(crate::data::SEPARATION_EFFECT.into()),
            sound: Some((sound.into(), volume, range)),
            aim: ClusterAim::Path,
            manual: false,
        };
        assert_eq!(c, [want], "every key but the bullet has a default, the effect and sound the original's");
        let c = with(json!([
            {"bullet": "A", "count": 7, "angle": 0.2, "shape": "fan", "offset": 1.5, "at": {"time": 0.4}, "keep_parent": true, "effect": "",
             "sound": "Pop", "sound_volume": 0.5, "sound_range": 300, "aim": "lob", "manual": true},
            {"bullet": "B", "at": {"distance": 20}, "aim": "down", "shape": "ring", "sound": ""},
            {"bullet": "C", "aim": "target"}
        ]))
        .unwrap()
        .cluster;
        assert_eq!(
            c[0],
            Separation {
                bullet: "A".into(),
                count: 7,
                angle: 0.2,
                shape: Spread::Fan,
                offset: 1.5,
                at: SplitAt::Time(0.4),
                keep_parent: true,
                effect: None,
                sound: Some(("Pop".into(), 0.5, 300.0)),
                aim: ClusterAim::Lob,
                manual: true
            }
        );
        assert_eq!((c[1].at, c[1].aim, c[1].shape, &c[1].sound), (SplitAt::Distance(20.0), ClusterAim::Down, Spread::Ring, &None));
        assert_eq!(c[2].aim, ClusterAim::Target);
        // A malformed value stops the load, naming the bullet.
        for bad in [
            json!({"bullet": "A"}),
            json!([{"count": 2}]),
            json!([{"bullet": "A", "count": "many"}]),
            json!([{"bullet": "A", "count": 0}]),
            json!([{"bullet": "A", "count": MAX_CHILDREN + 1}]),
            json!([{"bullet": "A", "shape": "star"}]),
            json!([{"bullet": "A", "at": "soon"}]),
            json!([{"bullet": "A", "at": {"time": -1}}]),
            json!([{"bullet": "A", "angle": -0.1}]),
            json!([{"bullet": "A", "aim": "up"}]),
            Value::Array(vec![json!({"bullet": "A"}); MAX_SEPARATIONS + 1]),
        ] {
            let e = with(bad.clone()).expect_err(&bad.to_string());
            assert!(e.contains("Bullet_Grape"), "{e}");
        }
        assert_eq!(with(Value::Array(vec![json!({"bullet": "A"}); MAX_SEPARATIONS])).unwrap().cluster.len(), MAX_SEPARATIONS);
    }

    /// Not retail: every payload block of a bullet acts (#257 step 5); one block alone reads as before. The `blast` block is a gravity
    /// well with `kind` `GravCharge` and no `gravity` block, is not read with `kind` `NovaMortar`, else a blast; `gravity` is read
    /// strictly.
    #[test]
    fn payload_blocks_combine_and_one_block_reads_as_before() {
        let p = |extra: Value| bullet_from_value("Bullet_Mix", with(bullet(), extra)).map(|b| b.payload);
        let blast = Some(BlastDef { radius: 9.0, duration: 1.0 });
        let mine = Some(MineDef { sight: 50.0, speed: 20.0 });
        let well = |radius, duration, magnitude| Some(GravDef { radius, duration, magnitude });
        assert_eq!(p(json!({"mine": {"sight": 50, "speed": 20}, "blast": {"radius": 9, "duration": 1}})).unwrap(), Payload { blast, mine, ..default() });
        assert_eq!(
            p(json!({"blast": {"radius": 9, "duration": 1}, "gravity": {"radius": 40, "duration": 5}})).unwrap(),
            Payload { blast, grav: well(40.0, 5.0, 40000.0), ..default() },
            "a blast and a well, the well's pull by default the original's"
        );
        assert_eq!(
            p(json!({"kind": "GravCharge", "blast": {"radius": 9, "duration": 1, "magnitude": 7}, "gravity": {"radius": 40, "duration": 5, "magnitude": 3}})).unwrap(),
            Payload { blast, grav: well(40.0, 5.0, 3.0), ..default() },
            "with `gravity`, a gravity charge's blast block is a blast"
        );
        assert_eq!(p(json!({"kind": "GravCharge", "blast": {"radius": 9, "duration": 1, "magnitude": 7}})).unwrap(), Payload { grav: well(9.0, 1.0, 7.0), ..default() });
        assert_eq!(p(json!({"kind": "NovaMortar", "blast": {"radius": 9}})).unwrap(), Payload { nova: true, ..default() }, "a Nova does not read its blast");
        assert_eq!(
            p(json!({"kind": "GravCharge", "blast": {"radius": 9, "duration": 1}, "mine": {"sight": 50, "speed": 20}})).unwrap(),
            Payload { blast, mine, ..default() },
            "a mine's kind is not read"
        );
        assert_eq!(p(json!({"kind": "NovaMortar", "mine": {"sight": 50, "speed": 20}})).unwrap(), Payload { mine, ..default() });
        assert_eq!(p(json!({"mine": {"sight": 50, "speed": 20}, "gravity": {"radius": 1, "duration": 2}})).unwrap(), Payload { mine, grav: well(1.0, 2.0, 40000.0), ..default() });
        for bad in [
            json!({"gravity": 5}),
            json!({"gravity": {"radius": 1}}),
            json!({"gravity": {"radius": "big", "duration": 1}}),
            json!({"gravity": {"radius": -1, "duration": 1}}),
            json!({"gravity": {"radius": 1, "duration": 1, "magnitud": 5}}),
        ] {
            let e = p(bad.clone()).expect_err(&bad.to_string());
            assert!(e.contains("Bullet_Mix"), "{e}");
        }
    }

    /// Not retail: a bullet's `repair` table (#257 step 5), read strictly: `[lower, upper]` by material.
    #[test]
    fn a_repair_table_reads_by_material_and_a_bad_one_stops_the_load() {
        let r = |extra: Value| bullet_from_value("Bullet_Mend", with(bullet(), extra)).map(|b| b.repair);
        assert_eq!(r(json!({})).unwrap(), None);
        assert_eq!(r(json!({"repair": {"Wood": [5, 10], "Cloth": [0, 3.5]}})).unwrap(), Some([("Wood".into(), [5.0, 10.0]), ("Cloth".into(), [0.0, 3.5])].into()));
        for bad in [
            json!({"repair": [5, 10]}),
            json!({"repair": {"Wood": [5]}}),
            json!({"repair": {"Wood": [5, 10, 1]}}),
            json!({"repair": {"Wood": [10, 5]}}),
            json!({"repair": {"Wood": [-1, 5]}}),
            json!({"repair": {"wood": [5, 10]}}),
            json!({"repair": {"Hull Wood": [5, 10]}}),
        ] {
            let e = r(bad.clone()).expect_err(&bad.to_string());
            assert!(e.contains("Bullet_Mend"), "{e}");
        }
    }

    /// A cluster child must be a bullet of the table, and no bullet may split into itself through its children.
    #[test]
    fn cluster_children_must_exist_and_not_go_round_in_a_circle() {
        let b = |children: &[&str]| {
            let mut v = bullet();
            v["cluster"] = children.iter().map(|c| json!({"bullet": c})).collect();
            bullet_from_value("", v).unwrap()
        };
        let table = |t: &[(&str, &[&str])]| t.iter().map(|(n, c)| (n.to_string(), b(c))).collect::<HashMap<_, _>>();
        assert_eq!(check_clusters(&table(&[("A", &["B", "B"]), ("B", &["C"]), ("C", &[])])), Ok(()), "a chain, a child twice");
        let e = check_clusters(&table(&[("A", &["B"]), ("B", &["Gone"])])).unwrap_err();
        assert!(e.contains("\"B\"") && e.contains("Gone"), "{e}");
        let e = check_clusters(&table(&[("A", &["B"]), ("B", &["C"]), ("C", &["A"])])).unwrap_err();
        assert!(e.contains("circle"), "{e}");
        assert!(check_clusters(&table(&[("A", &["A"])])).unwrap_err().contains("\"A\""));
    }
}
