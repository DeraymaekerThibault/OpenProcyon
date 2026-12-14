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

/// The keys of a gun entry that name a bullet (a key of `data/weapons/bullets.json`), the ones the loader reads (`GunDoc`):
/// the bullet it fires and the second one it can switch to. `NoBulletType` in the second means none.
pub const BULLET_KEYS: [&str; 2] = ["BulletTypeName_Primary", "BulletTypeName_Secondary"];

/// The gun keys `GunDoc::into_def` fills in when an entry leaves them out, and from what: the `x-default-from` of the published guns
/// schema (`authoring::annotate`), as `SHIP_FILLS` is for ships.
pub const GUN_FILLS: &[(&str, super::Fill)] = &[("Can Be Fired While Cloaked", super::Fill::Bullet)];

/// A field the original reader took with `as_str()`, `as_f64()`, ... and a default: a missing value or one of the wrong type is `None`.
pub(crate) fn lenient<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    Ok(Value::deserialize(d).ok().and_then(|v| serde_json::from_value(v).ok()))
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
    /// Not retail: a beam gun's `beam` block (`charge`, `duration`, `tick`, `ramp`, `max_power`; see docs/modding.md "A new weapon").
    /// Not retail: the mod beam block (`BeamDef::from_json` keeps its own defaults).
    #[serde(default)]
    #[schemars(title = "Beam", extend("x-group" = "Firing"))]
    beam: Value,
}

impl GunDoc {
    pub(super) fn into_def(self) -> GunDef {
        let f = |v: f64| v as f32;
        let bullet = self.bullet;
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
            family: GunFamily::Cannon,
            bullet_family: GunFamily::of(&bullet),
            bullet_torpedo: is_torpedo_bullet(&bullet),
            cloak_fire: self.cloak_fire.unwrap_or_else(|| is_torpedo_bullet(&bullet) || bullet == "Bullet_Gattling"),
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
            beam: BeamDef::from_json(&self.beam),
        }
    }
}

/// One entry of `bullets.json`.
#[derive(Deserialize, JsonSchema)]
// `x-groups`: the form sections, in order; each key names its own with `x-group`.
#[schemars(extend("x-groups" = ["Basics", "Flight", "Payload", "Look and sound"]))]
pub(super) struct BulletDoc {
    /// Torpedoes only: `Mass`, `MaxThrust`, `MaxSpeed`, `RotationalFriction`, `MaxAngularAcceleration` for guided flight.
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
    /// An exploding shell: a blast sphere growing to `radius` over `duration` seconds. With `kind` `GravCharge`, a gravity well of
    /// `radius` that pulls everything inside toward its centre for `duration` seconds, `magnitude` at its strongest (default 40000).
    /// Not read with `mine` or with `kind` `NovaMortar`.
    #[serde(default)]
    #[schemars(title = "Blast", extend("x-group" = "Payload"))]
    blast: Value,
    /// A mine, `sight` and `speed`: it drifts at `speed` toward ships within `sight` and bursts on contact. Wins over `blast`.
    #[serde(default)]
    #[schemars(title = "Mine", extend("x-group" = "Payload"))]
    mine: Value,
    /// Looping sound of the flying shell: `[name, volume, max distance]`; any other value plays none.
    #[serde(default)]
    #[schemars(title = "Flight sound", extend("x-group" = "Look and sound"))]
    travel_snd: Value,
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
}

impl BulletDoc {
    /// `name` only appears in the errors.
    pub(super) fn into_def(self, name: &str) -> Result<BulletDef, String> {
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
        let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let payload = match (self.kind.as_deref().unwrap_or(""), &self.blast, &self.mine) {
            (_, _, m) if m.is_object() => Payload::Mine { sight: f(m, "sight"), speed: f(m, "speed") },
            ("NovaMortar", ..) => Payload::Nova,
            // 40000: the retail value, for imports made before `magnitude` was exported.
            ("GravCharge", bl, _) => Payload::Grav { radius: f(bl, "radius"), duration: f(bl, "duration"), magnitude: bl["magnitude"].as_f64().map_or(40000.0, |m| m as f32) },
            (_, bl, _) if bl.is_object() => Payload::Blast { radius: f(bl, "radius"), duration: f(bl, "duration") },
            _ => Payload::Shell,
        };
        Ok(BulletDef {
            physics,
            glb: self.glb,
            lifetime: self.lifetime as f32,
            hitpoints: self.hitpoints.unwrap_or(BULLET_HITPOINTS) as f32,
            impact_vol: self.impact_vol as f32,
            impact_max: self.impact_max as f32,
            impact_snd: self.impact_snd,
            family: GunFamily::Cannon,
            torpedo: false,
            net: self.net.map(|n| (n.get("duration").and_then(Value::as_f64).unwrap_or(0.0) as f32, n.get("dissipated").and_then(Value::as_f64).unwrap_or(0.0) as f32)),
            hit_fx: self.hit_fx,
            bullet_fx: self.bullet_fx,
            payload,
            travel_snd: self.travel_snd.as_array().and_then(|a| Some((a.first()?.as_str()?.to_string(), a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32))),
            decal: self.decal.and_then(|d| ["Small", "Medium", "Large"].iter().position(|x| *x == d)).map(|i| i as u8),
            ricochet_snd: self.ricochet_snd.map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            damage,
        })
    }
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

/// A gun entry as a def, the gun's name fixing its family. Errors name the entry and the field.
pub fn gun_from_value(name: &str, v: Value) -> Result<GunDef, String> {
    let doc: GunDoc = serde_json::from_value(v).map_err(|e| format!("gun {name:?}: {e}"))?;
    Ok(GunDef { family: GunFamily::of(name), ..doc.into_def() })
}

/// A bullet entry as a def, the bullet's name fixing its family and torpedo flag.
pub fn bullet_from_value(name: &str, v: Value) -> Result<BulletDef, String> {
    let doc: BulletDoc = serde_json::from_value(v).map_err(|e| format!("bullet {name:?}: {e}"))?;
    Ok(BulletDef { family: GunFamily::of(name), torpedo: is_torpedo_bullet(name), ..doc.into_def(name)? })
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
/// resolved (an unknown parent, a circle, an `extends` that is not a string); those are left as written. The entry's own name still
/// decides its weapon family (`GunFamily::of`), never its parent's.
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
fn table<T>(root: &std::path::Path, rel: &str, entry: fn(&str, Value) -> Result<T, String>) -> Result<HashMap<String, T>, String> {
    let path = &root.join(rel);
    let mut entries: serde_json::Map<String, Value> = load(path).map_err(|e| e.to_string())?;
    let source = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some((name, why)) = resolve_entries(rel, &mut entries).into_iter().next() {
        return Err(format!("{} (source {}): entry {name:?} {why}", path.display(), source.display()));
    }
    entries.into_iter().map(|(name, v)| entry(&name, v).map(|t| (name, t)).map_err(|e| format!("{} (source {}): {e}", path.display(), source.display()))).collect()
}

/// Every gun and bullet definition (`data/weapons/*.json`), shared by all ships.
pub fn try_load_weapons(root: &std::path::Path) -> Result<(HashMap<String, GunDef>, HashMap<String, BulletDef>), String> {
    Ok((table(root, GUNS, gun_from_value)?, table(root, BULLETS, bullet_from_value)?))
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
        let old = GunDef { family: GunFamily::of(name), ..super::super::legacy::gun_def(g) };
        assert_eq!(gun_from_value(name, g.clone()).unwrap(), old, "{g}");
    }

    #[test]
    fn a_minimal_gun_gets_every_default_and_matches_the_untyped_reader() {
        let g = gun_from_value("Gun_Torpedo", gun()).unwrap();
        assert_eq!((g.burst, g.muzzle, g.points, g.exclusion, g.sound, g.lob), (3, 900.0, None, None, None, None));
        assert!(g.cloak_fire && g.bullet_torpedo, "torpedoes fire cloaked unless the gun says otherwise");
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
        both("Gun_Mortar", &odd);
        odd["SoundName"] = json!("Fire");
        both("Gun_Cannon", &odd);
        assert_eq!(gun_from_value("Gun_Cannon", odd).unwrap().sound, Some(("Fire".into(), 1.0, 600.0)));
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
    }

    #[test]
    fn bullets_default_like_the_untyped_reader_and_report_bad_entries_by_name() {
        let old = BulletDef { family: GunFamily::of("Bullet_Mod"), torpedo: false, ..super::super::legacy::bullet_def(&bullet()) };
        let b = bullet_from_value("Bullet_Mod", bullet()).unwrap();
        assert_eq!(b, old);
        assert_eq!((b.hitpoints, b.damage["Wood"], b.damage["Stone"], b.payload), (1.0, [1.0, 2.0, 0.0, 0.0, 0.0], [0.0; 5], Payload::Shell));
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
}
