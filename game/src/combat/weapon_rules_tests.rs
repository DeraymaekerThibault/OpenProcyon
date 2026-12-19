//! #257, the safety net for data-driven weapons. Tests over every retail gun and bullet and every `mods/` weapon file:
//!
//! - `resolved_behaviour_is_unchanged`: each entry's behaviour as the engine resolves it, compared with a frozen copy of the rules
//!   of 2026-12 (`frozen`, when a weapon's name decided much of it) computed from the same JSON at test time. No weapon table is
//!   copied here (hard rule 1): only names and constants the engine already holds; a step that moves a rule to data must keep this
//!   test passing for retail. Do not edit `frozen` to make a change pass: a retail difference is a behaviour change. The planned
//!   exceptions: the entries a mod's files add or give an `extends` or a `cluster` (step 2, step 4), and `CHANGED`
//!   (step 2, where name and data disagreed on retail and play cannot tell).
//! - `name_fallbacks_never_apply_to_retail`: the name rules left for a gun that leaves its key out are never used by retail.
//!
//! Left out: name rules outside play. The Arms screen's swap rule for a gun with no `Mount Type` (`crew_arms::fitting::family`,
//! checked below to be unused by retail, which writes the key on every gun) and the dev smokes' gun filters (`smoke/`).

use bevy::prelude::Vec3;
use serde_json::{Map, Value};

use super::*;

/// One set of weapon tables: retail, or retail with one mod's weapon files merged in and `extends` resolved, as the loader reads it.
struct Tables {
    label: String,
    guns: Map<String, Value>,
    bullets: Map<String, Value>,
    /// The entries the mod's files add, or change with an `extends` or a `cluster` (none for retail): new behaviour by design (an
    /// `extends` parent's, step 2; a `cluster`, step 4), so `resolved_behaviour_is_unchanged` leaves them out.
    own: std::collections::HashSet<String>,
}

/// A weapons file: None when it does not exist; a file that does not read fails the test (it must not pass as "no assets").
fn read_file(path: &std::path::Path) -> Option<Value> {
    path.exists().then(|| try_json(path).unwrap_or_else(|| panic!("{} does not read", path.display())))
}

/// Retail and every `mods/` directory with weapon files, each mod alone over retail (no maintained mod's weapons depend on another
/// mod); None without imported assets.
fn tables() -> Option<Vec<Tables>> {
    let weapons = crate::assets_dir().join("data/weapons");
    let (guns, bullets) = (read_file(&weapons.join("guns.json"))?, read_file(&weapons.join("bullets.json"))?);
    let read = |label: &str, guns: &Value, bullets: &Value, own| {
        let (mut guns, mut bullets) = (guns.as_object().unwrap().clone(), bullets.as_object().unwrap().clone());
        assert!(resolve_entries(GUNS, &mut guns).is_empty() && resolve_entries(BULLETS, &mut bullets).is_empty(), "{label}: extends");
        Tables { label: label.into(), guns, bullets, own }
    };
    let mut out = vec![read("retail", &guns, &bullets, default())];
    let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
    for m in std::fs::read_dir(mods).unwrap().flatten() {
        let mut own = std::collections::HashSet::new();
        let mut over = |file: &str, base: &Value| {
            let over = read_file(&m.path().join("data/weapons").join(file))?;
            // New entries, and changed ones that take a parent's behaviour or split: a mod's change to anything else must keep it.
            let changed = |(n, e): (&String, &Value)| (base.get(n).is_none() || e.get("extends").is_some() || e.get("cluster").is_some()).then(|| n.clone());
            own.extend(over.as_object().into_iter().flatten().filter_map(changed));
            let mut v = base.clone();
            crate::modding::merge(&mut v, &over);
            Some(v)
        };
        let (g, b) = (over("guns.json", &guns), over("bullets.json", &bullets));
        if g.is_some() || b.is_some() {
            out.push(read(&m.file_name().to_string_lossy(), g.as_ref().unwrap_or(&guns), b.as_ref().unwrap_or(&bullets), own));
        }
    }
    Some(out)
}

/// The library the engine builds from `t` (no ship classes).
fn library(t: &Tables) -> Library {
    let mut guns = t.guns.iter().map(|(n, v)| (n.clone(), gun_from_value(n, v.clone()).unwrap_or_else(|e| panic!("{}: {e}", t.label)))).collect();
    let bullets = t.bullets.iter().map(|(n, v)| (n.clone(), bullet_from_value(n, v.clone()).unwrap_or_else(|e| panic!("{}: {e}", t.label)))).collect();
    crate::data::link_bullets(&mut guns, &bullets);
    Library { classes: vec![], guns, bullets, names: default(), clips: default() }
}

/// What a gun does, as far as its name or a behaviour flag decides it (numbers are covered by the typed-reader and digest tests).
#[derive(Debug, PartialEq)]
struct GunBehaviour {
    /// The player arms its bank and clicks the sea to fire it; an island tower may use it (`is_indirect`).
    indirect: bool,
    /// Grapples (`boarding::fires_harpoon`).
    grapple: bool,
    /// Fires on the fixed high arc at this angle.
    lob: Option<f32>,
    point_defense: bool,
    /// The gunners shorten its reload.
    torpedo_launcher: bool,
    cloak_fire: bool,
    /// Its shells launch level, lead as torpedoes do, and the crew calls "torpedoes away" (`GunDef::bullet_torpedo`).
    torpedo: bool,
    /// The crew says nothing when it fires (`Fired::mine`).
    mine_callout: bool,
    /// The mine-laying routine fires it (its bullet's payload is a mine).
    lays_mines: bool,
    /// The lob cursor and marker art of its bank (with a firing solution, then without).
    lob_cursor: Option<[String; 2]>,
    lob_marker: Option<[String; 2]>,
    /// A click on its bank's icon fires it once.
    bank_click_fires: bool,
    /// Panic fire fires it.
    panic_fires: bool,
    /// The HUD icon.
    icon: String,
}

/// What a bullet does, as far as its name or a behaviour key decides it.
#[derive(Debug, PartialEq)]
struct BulletBehaviour {
    payload: Payload,
    /// Goes off at its lifetime's end, currents push it, its hits are logged (`BulletDef::torpedo`).
    torpedo: bool,
    /// Steered by its `physics` block.
    steered: bool,
    /// Point defence shoots at it.
    interceptable: bool,
    cluster: Option<Cluster>,
}

/// How a bullet splits in flight (in retail only the Nova mortar, once, at the top of its arc).
#[derive(Debug, PartialEq)]
struct Cluster {
    /// How many separations.
    separations: usize,
    child: String,
    /// The children's starts and velocities for a parent at the origin flying at `SPLIT_PROBE`.
    starts: Vec<Vec3>,
    velocities: Vec<Vec3>,
    flash: String,
    sound: (String, f32, f32),
    at: SplitAt,
    keep_parent: bool,
}

/// A parent velocity to split, not level so the pattern's both axes show.
const SPLIT_PROBE: Vec3 = Vec3::new(30.0, -2.0, -40.0);

/// The engine's resolution of gun `name`.
fn live_gun(lib: &Library, name: &str) -> GunBehaviour {
    let g = &lib.guns[name];
    let lays_mines = lib.bullets[&g.bullet].payload.mine.is_some();
    let indirect = is_indirect(lib, name);
    GunBehaviour {
        indirect,
        grapple: crate::boarding::fires_harpoon(lib, name),
        lob: g.lob,
        point_defense: g.point_defense,
        torpedo_launcher: g.torpedo_launcher,
        cloak_fire: g.cloak_fire,
        torpedo: g.bullet_torpedo,
        mine_callout: g.bullet_mine,
        lays_mines,
        lob_cursor: g.lob_cursor.clone(),
        lob_marker: g.lob_marker.clone(),
        bank_click_fires: gunnery::bank_click_fires(g, indirect, lays_mines),
        panic_fires: gunnery::panic_fires(g, lays_mines),
        icon: gun_icon(lib, name),
    }
}

/// The engine's resolution of bullet `name`.
fn live_bullet(lib: &Library, name: &str) -> BulletBehaviour {
    let b = &lib.bullets[name];
    BulletBehaviour {
        payload: b.payload,
        torpedo: b.torpedo,
        steered: b.physics.is_some(),
        interceptable: shells::interceptable(b.torpedo, &b.payload),
        cluster: b.cluster.first().map(|c| {
            // No target: the target aims fly on along the path, as the path aim does.
            let children = lob::children(c, Vec3::ZERO, SPLIT_PROBE, 9.8, None, None);
            Cluster {
                separations: b.cluster.len(),
                child: c.bullet.clone(),
                starts: children.iter().map(|x| x.0).collect(),
                velocities: children.iter().map(|x| x.1).collect(),
                flash: c.effect.clone().unwrap_or_default(),
                sound: c.sound.clone().unwrap_or_default(),
                at: c.at,
                keep_parent: c.keep_parent,
            }
        }),
    }
}

/// The weapon rules as they stood before #257 (2026-12), restated from the raw JSON entries so they stay fixed while the engine
/// moves them to data. Keep in step with nothing: this is the reference.
mod frozen {
    use super::*;

    /// The family a name stands for: the first fragment it contains, in this order.
    pub fn family(name: &str) -> &'static str {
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
        ORDER.into_iter().find(|n| name.contains(n)).unwrap_or("Cannon")
    }
    pub fn indirect(name: &str) -> bool {
        matches!(family(name), "GravCharge" | "NovaMortar" | "StarMortar" | "Mortar" | "StarMine" | "Mine")
    }
    pub fn is_mine(name: &str) -> bool {
        matches!(family(name), "StarMine" | "Mine")
    }
    pub fn torpedo(name: &str) -> bool {
        name.starts_with("Bullet_Torpedo")
    }
    fn flag(v: &Value, key: &str) -> bool {
        v[key].as_bool().unwrap_or(false)
    }

    pub fn gun(name: &str, g: &Value, bullets: &Map<String, Value>) -> GunBehaviour {
        let bullet = g["BulletTypeName_Primary"].as_str().unwrap();
        let lob = flag(g, "Is Lobbing Gun").then(|| g["LobAngle"].as_f64().unwrap_or(0.785) as f32);
        let point_defense = flag(g, "Is PointDefense Gun");
        let lays_mines = bullets[bullet]["mine"].is_object();
        GunBehaviour {
            indirect: indirect(name),
            grapple: family(name) == "Harpoon",
            lob,
            point_defense,
            torpedo_launcher: flag(g, "Is TorpedoLauncher Gun"),
            cloak_fire: g["Can Be Fired While Cloaked"].as_bool().unwrap_or(torpedo(bullet) || bullet == "Bullet_Gattling"),
            torpedo: torpedo(bullet),
            mine_callout: is_mine(bullet),
            lays_mines,
            lob_cursor: lob_art(bullet).map(|(c, _)| [format!("Cursor_PrimaryShip_SetLobTarget_{c}"), format!("Cursor_PrimaryShip_SetLobTarget_{c}_HAS_NO_FIRING_SOLUTION")]),
            lob_marker: lob_art(bullet).map(|(_, m)| [format!("LOBTARGET_{m}.glb"), format!("LOBTARGET_{m}_HAS_NO_FIRING_SOLUTION.glb")]),
            bank_click_fires: !indirect(name) && !point_defense && !lays_mines,
            panic_fires: lob.is_none() && !point_defense && !lays_mines,
            icon: icon(name),
        }
    }

    /// The lob cursor and marker art a bullet's family has.
    fn lob_art(bullet: &str) -> Option<(&'static str, &'static str)> {
        match family(bullet) {
            "GravCharge" => Some(("GravCharge", "GRAVCHARGE")),
            "NovaMortar" => Some(("NovaMortar", "NOVAMORTAR")),
            "StarMortar" => Some(("StarMortar", "STARMORTAR")),
            _ => None,
        }
    }

    /// The HUD icon: the family's art, sized by Heavy / Light (else Medium) and Dual for lancers and plasma guns.
    fn icon(g: &str) -> String {
        let size = ["Heavy", "Light"].into_iter().find(|s| g.contains(s)).unwrap_or("Medium");
        let dual = if g.contains("Dual") { "Dual_" } else { "" };
        let kind = match family(g) {
            "Harpoon" => "Harpoon".into(),
            "GravCharge" => "GravityCharge".into(),
            "EnergyNet" => "EnergyNetLauncher".into(),
            "Gattling" => "GattlingGun".into(),
            "ArcturianFire" => "FireLauncher".into(),
            "NovaMortar" => "NovaMortar".into(),
            "StarMortar" => "StarMortar".into(),
            "StarMine" => "StarMine".into(),
            "Torpedo" => "Torpedo".into(),
            "Lancer" => format!("Lancer_{dual}{size}"),
            "Plasma" => format!("PlasmaGun_{dual}{size}"),
            "Carronade" => format!("Carronaid_{}", if size == "Medium" { "Mediuam" } else { size }),
            _ => format!("Cannon_{size}"),
        };
        format!("WeaponBar_GunIcon_{kind}")
    }

    pub fn bullet(name: &str, b: &Value) -> BulletBehaviour {
        let f = |v: &Value, k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let (kind, blast, mine) = (b["kind"].as_str().unwrap_or(""), &b["blast"], &b["mine"]);
        let payload = if mine.is_object() {
            Payload { mine: Some(MineDef { sight: f(mine, "sight"), speed: f(mine, "speed") }), ..Default::default() }
        } else if kind == "NovaMortar" {
            Payload { nova: true, ..Default::default() }
        } else if kind == "GravCharge" {
            let magnitude = blast["magnitude"].as_f64().map_or(40000.0, |m| m as f32);
            Payload { grav: Some(GravDef { radius: f(blast, "radius"), duration: f(blast, "duration"), magnitude }), ..Default::default() }
        } else if blast.is_object() {
            Payload { blast: Some(BlastDef { radius: f(blast, "radius"), duration: f(blast, "duration") }), ..Default::default() }
        } else {
            Payload::default()
        };
        // Five children: one straight on, four turned 0.1 rad either way about the parent's up and right axes (PROVISIONAL, as
        // `lob::spread`: not rolled with the shell's spin).
        let split = |v: Vec3| {
            let right = v.cross(Vec3::Y).normalize_or(Vec3::X);
            let up = right.cross(v).normalize_or(Vec3::Y);
            [(0.0, 0.0), (-0.1, -0.1), (0.1, -0.1), (-0.1, 0.1), (0.1, 0.1)].map(|(yaw, pitch)| Quat::from_axis_angle(up, yaw) * Quat::from_axis_angle(right, pitch) * v).into()
        };
        BulletBehaviour {
            payload,
            torpedo: torpedo(name),
            steered: b["physics"].is_object(),
            interceptable: torpedo(name) || mine.is_object(),
            cluster: payload.nova.then(|| Cluster {
                separations: 1,
                child: "Bullet_NovaMortar_Secondary".into(),
                starts: vec![Vec3::ZERO; 5],
                velocities: split(SPLIT_PROBE),
                flash: "Lancer_Muzzle_Flash".into(),
                sound: ("Weapon_Novamortar_Detonate".into(), 1.0, 900.0),
                at: SplitAt::Apex,
                keep_parent: false,
            }),
        }
    }
}

/// Retail guns whose resolved behaviour step 2 changed on purpose, where the name and the data disagreed. The island volcano's gun
/// lobs (`Is Lobbing Gun`) under a name of no lobbing family: it is now indirect, so a bank of it would arm instead of firing on a
/// click, with the star mortar's cursor and marker (its bullet is a blast). Play cannot tell: only island classes mount it (checked
/// below), and an island tower reads `Is Lobbing Gun` the same way as before.
const CHANGED: &[&str] = &["Gun_Volcano"];

/// The ship classes of the import that mount gun `gun`.
fn mounted_by(gun: &str) -> Vec<String> {
    let ships = crate::assets_dir().join("ships");
    let mut out = vec![];
    for dir in std::fs::read_dir(ships).unwrap().flatten() {
        let Some(ship) = try_json(&dir.path().join("ship.json")) else { continue };
        if ship["guns"].as_object().is_some_and(|g| g.values().any(|m| m["gun"] == gun)) {
            out.push(dir.file_name().to_string_lossy().into_owned());
        }
    }
    out
}

#[test]
#[ignore = "needs imported assets"]
fn resolved_behaviour_is_unchanged() {
    let Some(all) = tables() else {
        eprintln!("skipped: no imported data/weapons");
        return;
    };
    let mut differ = vec![];
    for t in &all {
        let lib = library(t);
        for (name, g) in t.guns.iter().filter(|(n, _)| !t.own.contains(*n)) {
            let (live, mut frozen) = (live_gun(&lib, name), frozen::gun(name, g, &t.bullets));
            if CHANGED.contains(&name.as_str()) {
                assert!(live.lob.is_some() && live.indirect && !frozen.indirect && !live.bank_click_fires, "{name}: {live:?}");
                let by = mounted_by(name);
                assert!(!by.is_empty() && by.iter().all(|c| c.starts_with("Island_")), "{name} is mounted by {by:?}");
                (frozen.indirect, frozen.bank_click_fires, frozen.lob_cursor, frozen.lob_marker) =
                    (live.indirect, live.bank_click_fires, live.lob_cursor.clone(), live.lob_marker.clone());
            }
            if live != frozen {
                differ.push(format!("{}: gun {name}\n  now    {live:?}\n  before {frozen:?}", t.label));
            }
        }
        for (name, b) in t.bullets.iter().filter(|(n, _)| !t.own.contains(*n)) {
            let (live, frozen) = (live_bullet(&lib, name), frozen::bullet(name, b));
            if live != frozen {
                differ.push(format!("{}: bullet {name}\n  now    {live:?}\n  before {frozen:?}", t.label));
            }
        }
    }
    assert!(differ.is_empty(), "{} weapon(s) behave differently:\n{}", differ.len(), differ.join("\n"));
}

#[test]
#[ignore = "needs imported assets"]
fn name_fallbacks_never_apply_to_retail() {
    let Some(all) = tables() else {
        eprintln!("skipped: no imported data/weapons");
        return;
    };
    // Keys a gun may leave out, the name then deciding: `Can Be Fired While Cloaked` (true for a torpedo-named or the gattling's
    // bullet) and `Mount Type` (the Arms screen swaps by name). Every retail gun writes both, so on retail these name rules never apply.
    let by_name: Vec<_> =
        (all[0].guns.iter()).flat_map(|(n, g)| ["Can Be Fired While Cloaked", "Mount Type"].into_iter().filter(|k| g.get(k).is_none()).map(move |k| (n, k))).collect();
    assert!(by_name.is_empty(), "retail guns without the key, the name deciding: {by_name:?}");
}
