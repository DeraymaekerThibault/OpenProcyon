//! #257 step 1, the safety net for data-driven weapons. Two tests over every retail gun and bullet and every `mods/` weapon file:
//!
//! - `name_rules_against_data_keys`: where a weapon's name decides behaviour, whether the data key that could decide it instead
//!   says the same. The places where they disagree are listed in `KNOWN_DISAGREEMENTS`, the input of step 2.
//! - `resolved_behaviour_is_unchanged`: each entry's behaviour as the engine resolves it, compared with a frozen copy of the rules
//!   of 2026-12 (`frozen`) computed from the same JSON at test time. No weapon table is copied here (hard rule 1): only names and
//!   constants the engine already holds; a later step that moves a rule to data must keep this test passing for retail. Do not edit `frozen` to make a change pass: a retail difference is
//!   a behaviour change. Entries with an `extends` parent are the one planned exception (step 2: they inherit the parent's behaviour).
//!
//! Left out: name rules outside play. The Arms screen's swap rule for a gun with no `Mount Type` (`crew_arms::fitting::family`,
//! checked below to be unused by retail, which writes the key on every gun) and the dev smokes' gun filters (`smoke/`).

use std::collections::BTreeSet;

use bevy::prelude::Vec3;
use serde_json::{Map, Value};

use super::*;

/// One set of weapon tables: retail, or retail with one mod's weapon files merged in and `extends` resolved, as the loader reads it.
struct Tables {
    label: String,
    guns: Map<String, Value>,
    bullets: Map<String, Value>,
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
    let read = |label: &str, guns: &Value, bullets: &Value| {
        let (mut guns, mut bullets) = (guns.as_object().unwrap().clone(), bullets.as_object().unwrap().clone());
        assert!(resolve_entries(GUNS, &mut guns).is_empty() && resolve_entries(BULLETS, &mut bullets).is_empty(), "{label}: extends");
        Tables { label: label.into(), guns, bullets }
    };
    let mut out = vec![read("retail", &guns, &bullets)];
    let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
    for m in std::fs::read_dir(mods).unwrap().flatten() {
        let over = |file: &str, base: &Value| {
            let over = read_file(&m.path().join("data/weapons").join(file))?;
            let mut v = base.clone();
            crate::modding::merge(&mut v, &over);
            Some(v)
        };
        let (g, b) = (over("guns.json", &guns), over("bullets.json", &bullets));
        if g.is_some() || b.is_some() {
            out.push(read(&m.file_name().to_string_lossy(), g.as_ref().unwrap_or(&guns), b.as_ref().unwrap_or(&bullets)));
        }
    }
    Some(out)
}

/// The library the engine builds from `t` (no ship classes).
fn library(t: &Tables) -> Library {
    let guns = t.guns.iter().map(|(n, v)| (n.clone(), gun_from_value(n, v.clone()).unwrap_or_else(|e| panic!("{}: {e}", t.label)))).collect();
    let bullets = t.bullets.iter().map(|(n, v)| (n.clone(), bullet_from_value(n, v.clone()).unwrap_or_else(|e| panic!("{}: {e}", t.label)))).collect();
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
    /// The lob cursor and marker art of its bank.
    lob_cursor: Option<LobKind>,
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

/// How a bullet splits in flight (today only the Nova mortar, at the top of its arc).
#[derive(Debug, PartialEq)]
struct Cluster {
    child: String,
    /// The children's velocities for a parent flying at `SPLIT_PROBE`.
    velocities: Vec<Vec3>,
    flash: String,
    sound: (String, f32, f32),
}

/// A parent velocity to split, not level so the pattern's both axes show.
const SPLIT_PROBE: Vec3 = Vec3::new(30.0, -2.0, -40.0);

/// The engine's resolution of gun `name`.
fn live_gun(lib: &Library, name: &str) -> GunBehaviour {
    let g = &lib.guns[name];
    let lays_mines = matches!(lib.bullets[&g.bullet].payload, Payload::Mine { .. });
    let indirect = is_indirect(lib, name);
    GunBehaviour {
        indirect,
        grapple: crate::boarding::fires_harpoon(lib, name),
        lob: g.lob,
        point_defense: g.point_defense,
        torpedo_launcher: g.torpedo_launcher,
        cloak_fire: g.cloak_fire,
        torpedo: g.bullet_torpedo,
        mine_callout: g.bullet_family.is_mine(),
        lays_mines,
        lob_cursor: lob_kind(g.bullet_family),
        bank_click_fires: gunnery::bank_click_fires(g, indirect, lays_mines),
        panic_fires: gunnery::panic_fires(g, lays_mines),
        icon: gun_icon(name),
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
        cluster: matches!(b.payload, Payload::Nova).then(|| Cluster {
            child: lob::NOVA_SECONDARY.into(),
            velocities: lob::nova_split(SPLIT_PROBE).into(),
            flash: lob::NOVA_FLASH.into(),
            sound: (lob::NOVA_SOUND.0.into(), lob::NOVA_SOUND.1, lob::NOVA_SOUND.2),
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
            lob_cursor: match family(bullet) {
                "GravCharge" => Some(LobKind::GravCharge),
                "NovaMortar" => Some(LobKind::NovaMortar),
                "StarMortar" => Some(LobKind::StarMortar),
                _ => None,
            },
            bank_click_fires: !indirect(name) && !point_defense && !lays_mines,
            panic_fires: lob.is_none() && !point_defense && !lays_mines,
            icon: icon(name),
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
            Payload::Mine { sight: f(mine, "sight"), speed: f(mine, "speed") }
        } else if kind == "NovaMortar" {
            Payload::Nova
        } else if kind == "GravCharge" {
            Payload::Grav { radius: f(blast, "radius"), duration: f(blast, "duration"), magnitude: blast["magnitude"].as_f64().map_or(40000.0, |m| m as f32) }
        } else if blast.is_object() {
            Payload::Blast { radius: f(blast, "radius"), duration: f(blast, "duration") }
        } else {
            Payload::Shell
        };
        // Five children: one straight on, four turned 0.1 rad either way about the parent's up and right axes (PROVISIONAL, as
        // `lob::nova_split`: not rolled with the shell's spin).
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
            cluster: matches!(payload, Payload::Nova).then(|| Cluster {
                child: "Bullet_NovaMortar_Secondary".into(),
                velocities: split(SPLIT_PROBE),
                flash: "Lancer_Muzzle_Flash".into(),
                sound: ("Weapon_Novamortar_Detonate".into(), 1.0, 900.0),
            }),
        }
    }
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
        for (name, g) in &t.guns {
            let (live, frozen) = (live_gun(&lib, name), frozen::gun(name, g, &t.bullets));
            if live != frozen {
                differ.push(format!("{}: gun {name}\n  now    {live:?}\n  before {frozen:?}", t.label));
            }
        }
        for (name, b) in &t.bullets {
            let (live, frozen) = (live_bullet(&lib, name), frozen::bullet(name, b));
            if live != frozen {
                differ.push(format!("{}: bullet {name}\n  now    {live:?}\n  before {frozen:?}", t.label));
            }
        }
    }
    assert!(differ.is_empty(), "{} weapon(s) behave differently:\n{}", differ.len(), differ.join("\n"));
}

/// A rule where the name decides and a data key could: (rule id, what the name says, what the data says).
type Check = (&'static str, bool, bool);

/// The name rules of a gun next to the data keys that could replace them.
fn gun_checks(lib: &Library, name: &str) -> Vec<Check> {
    let g = &lib.guns[name];
    let b = &lib.bullets[&g.bullet];
    let lays_mines = matches!(b.payload, Payload::Mine { .. });
    let grappling = g.secondary.as_ref().and_then(|s| lib.bullets.get(s)).is_some();
    vec![
        // The player's arm-then-click flow and an island tower's use of the gun (name) against `Is Lobbing Gun` or a mine bullet.
        ("indirect-vs-lob-or-mine", is_indirect(lib, name), g.lob.is_some() || lays_mines),
        // Grappling (name) against a second bullet (`BulletTypeName_Secondary`, the grappling harpoon).
        ("harpoon-vs-secondary", crate::boarding::fires_harpoon(lib, name), grappling),
        // Level launch, torpedo lead and the "torpedoes away" callout (bullet name prefix) against the bullet's `physics` block.
        ("torpedo-vs-physics", g.bullet_torpedo, b.physics.is_some()),
        // The same against `Is TorpedoLauncher Gun`.
        ("torpedo-vs-launcher", g.bullet_torpedo, g.torpedo_launcher),
        // The crew's silence on firing (bullet name) against the bullet's `mine` block.
        ("mine-callout-vs-mine", g.bullet_family.is_mine(), lays_mines),
        // A lob cursor (bullet name) against `Is Lobbing Gun`.
        ("lob-cursor-vs-lob", lob_kind(g.bullet_family).is_some(), g.lob.is_some()),
    ]
}

/// The name rules of a bullet next to the data keys that could replace them.
fn bullet_checks(lib: &Library, name: &str, raw: &Value) -> Vec<Check> {
    let b = &lib.bullets[name];
    let kind = raw["kind"].as_str().unwrap_or("");
    // The `kind` each name family stands for (None: the family says nothing about the kind).
    let named_kind = match b.family {
        GunFamily::Torpedo => Some("Torpedo"),
        GunFamily::StarMine | GunFamily::Mine => Some("Mine"),
        GunFamily::NovaMortar => Some("NovaMortar"),
        GunFamily::StarMortar | GunFamily::Mortar => Some("StarMortar"),
        GunFamily::GravCharge => Some("GravCharge"),
        GunFamily::EnergyNet => Some("EnergyNet"),
        GunFamily::Harpoon => None,
        _ => Some("Bullet"),
    };
    vec![
        // Point defence, the lifetime-end burst and currents (name prefix) against the `physics` block.
        ("torpedo-vs-physics", b.torpedo, b.physics.is_some()),
        // The same against `kind` `Torpedo`.
        ("torpedo-vs-kind", b.torpedo, kind == "Torpedo"),
        // A mine name against the `mine` block.
        ("mine-name-vs-mine", b.family.is_mine(), matches!(b.payload, Payload::Mine { .. })),
        // The name's family against `kind` (a gun's lob cursor and mine callout read its bullet's name family).
        ("family-vs-kind", true, named_kind.is_none_or(|k| k == kind)),
    ]
}

/// Where name and data disagree on retail (entry, rule id). Step 2 starts from this list: a rule with no entry here can read its data
/// key at once; each entry here needs a key of its own whose default is the name rule.
const KNOWN_DISAGREEMENTS: &[(&str, &str)] = &[
    // An island's lobbing gun: no name rule makes it indirect or gives it a lob cursor (islands read `Is Lobbing Gun` as well).
    ("Gun_Volcano", "indirect-vs-lob-or-mine"),
    ("Gun_Volcano", "lob-cursor-vs-lob"),
    // `kind` StarMortar (a blast) under names of no family or of the Nova family (the Volcano's lob cursor reads Bullet_Magma's).
    ("Bullet_DarkMatterExplosion", "family-vs-kind"),
    ("Bullet_Magma", "family-vs-kind"),
    ("Bullet_NovaMortar_Secondary", "family-vs-kind"),
];

#[test]
#[ignore = "needs imported assets"]
fn name_rules_against_data_keys() {
    let Some(all) = tables() else {
        eprintln!("skipped: no imported data/weapons");
        return;
    };
    let mut found: Vec<BTreeSet<(String, &str)>> = vec![];
    for t in &all {
        let lib = library(t);
        let guns = t.guns.keys().flat_map(|n| gun_checks(&lib, n).into_iter().map(move |c| (n, c)));
        let bullets = t.bullets.iter().flat_map(|(n, v)| bullet_checks(&lib, n, v).into_iter().map(move |c| (n, c)));
        let differ: BTreeSet<(String, &str)> = guns.chain(bullets).filter(|(_, (_, name, data))| name != data).map(|(n, (id, ..))| (n.clone(), id)).collect();
        for (n, id) in &differ {
            eprintln!("{}: {n} {id}", t.label);
        }
        found.push(differ);
    }
    // Keys a gun may leave out, the name then deciding: `Can Be Fired While Cloaked` (true for a torpedo or the gattling's bullet)
    // and `Mount Type` (the Arms screen swaps by name). Every retail gun writes both, so on retail these name rules never apply.
    let by_name: Vec<_> =
        (all[0].guns.iter()).flat_map(|(n, g)| ["Can Be Fired While Cloaked", "Mount Type"].into_iter().filter(|k| g.get(k).is_none()).map(move |k| (n, k))).collect();
    assert!(by_name.is_empty(), "retail guns without the key, the name deciding: {by_name:?}");
    let known: BTreeSet<(String, &str)> = KNOWN_DISAGREEMENTS.iter().map(|(n, id)| (n.to_string(), *id)).collect();
    assert_eq!(found[0], known, "retail: name and data disagree elsewhere than the known places (update KNOWN_DISAGREEMENTS and the step 2 list in #257)");
    for (t, differ) in all.iter().zip(&found).skip(1) {
        let new: Vec<_> = differ.difference(&known).collect();
        assert!(new.is_empty(), "{}: a mod weapon's name and data disagree: {new:?}", t.label);
    }
}
