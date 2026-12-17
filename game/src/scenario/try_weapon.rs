//! Not retail: `--try-weapon <gun> [--ship <class>]`, a test battle to try one gun (#1039; the editor's "Try this weapon"). The
//! human's ship (`--ship`, else `ship::DEFAULT_SHIP`) carries the gun on every mount, whatever the mount type, and starts with auto
//! fire on and an attack order on the first target; the targets (`--enemies`, else `TARGET`) sit still around it on the test arena (the battle
//! without a map, `spawn::spawn_arena`) and never fire: their stance is `Dummy`. PROVISIONAL: the arena, the target and where it
//! sits are this engine's choice (a design guess, nothing the original has).

use bevy::prelude::*;

use crate::data::Library;

/// The flag.
pub const FLAG: &str = "--try-weapon";

/// The target when `--enemies` is not given: one hull, a large enough one to see every kind of shell land.
pub const TARGET: &str = "Ship_Pirate_Schooner";

/// How far from the human's ship the targets sit (the `--script fxtest` arena's distance).
pub const DISTANCE: f32 = 70.0;

/// The gun a try-weapon battle fits to every mount of the human's ship (`crew_arms` fits it in place of the record's guns).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct TryGun(pub String);

/// The first target, until the human's ship has its orders (`open_fire`).
#[derive(Component, Clone, Copy, Debug)]
pub struct FirstTarget(pub Entity);

/// Once the battle has loaded, the human's ship of a try-weapon battle gets auto fire on and an attack order on its first target,
/// through the order path as the player's own keys and click would.
pub fn open_fire(mut commands: Commands, loading: Option<Res<crate::loading::Loading>>, ships: Query<(Entity, &FirstTarget)>, mut orders: crate::commands::Orders) {
    if loading.is_some() {
        return;
    }
    for (ship, target) in &ships {
        orders.send(crate::commands::Kind::AutoFire { ship, on: true });
        orders.send(crate::commands::Kind::Target { ship, target: Some(target.0), spot: None });
        commands.entity(ship).remove::<FirstTarget>();
    }
}

/// The flags that start something else than the test arena (a map, a menu screen, a network game) or put ships beside the human's
/// where the targets sit: `--try-weapon` refuses them.
const REFUSED: [&str; 9] = ["--map", "--mission", "--lobby", "--menu", "--host", "--join", "--join-code", "--invite", "--allies"];

/// The gun `--try-weapon` names, if the flag is given; an error when it has no gun after it or comes with a flag of `REFUSED`.
pub fn from_args(args: &[String]) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|a| a == FLAG) else { return Ok(None) };
    let gun = args.get(i + 1).filter(|g| !g.starts_with("--")).ok_or_else(|| format!("{FLAG} takes a gun id (a key of data/weapons/guns.json)"))?;
    if let Some(other) = args.iter().find(|a| REFUSED.contains(&a.as_str())) {
        return Err(format!("{FLAG} plays on its own test arena: leave out {other}"));
    }
    Ok(Some(gun.clone()))
}

/// Why `gun` cannot be tried on a ship of class `ship` with this data (the mods laid over the assets), or none.
pub fn check(lib: &Library, gun: &str, ship: &str, targets: &[String]) -> Result<(), String> {
    if !lib.guns.contains_key(gun) {
        let mut near: Vec<&str> = lib.guns.keys().map(String::as_str).filter(|k| k.to_lowercase().contains(&gun.to_lowercase())).collect();
        near.sort_unstable();
        let hint = if near.is_empty() { String::new() } else { format!(" (did you mean {}?)", near.join(", ")) };
        return Err(format!("{FLAG} {gun}: no such gun in data/weapons/guns.json (the imported assets and the mods given){hint}"));
    }
    let class = |name: &str| lib.classes.iter().find(|c| c.name == name);
    match class(ship) {
        None => return Err(format!("{FLAG} {gun}: no ship class {ship} (--ship)")),
        Some(c) if c.is_lifeboat => return Err(format!("{FLAG} {gun}: {ship} is a lifeboat; give --ship a ship class")),
        Some(c) if c.mounts.is_empty() => return Err(format!("{FLAG} {gun}: {ship} has no gun mounts; give --ship another class")),
        Some(_) => {}
    }
    match targets.iter().find(|t| class(t).is_none()) {
        Some(t) => Err(format!("{FLAG} {gun}: no ship class {t} (--enemies)")),
        None => Ok(()),
    }
}

/// Where target `i` of a try-weapon battle sits, around the human's ship at the origin facing -z: to starboard first (the broadside
/// guns of most hulls), then ahead, to port and astern.
pub fn target_spot(i: usize) -> Vec3 {
    let a = -std::f32::consts::FRAC_PI_2 * (i % 4) as f32;
    let d = DISTANCE + 40.0 * (i / 4) as f32;
    Vec3::new(bevy::math::ops::cos(a) * d, 0.0, bevy::math::ops::sin(a) * d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_flag_takes_a_gun_and_no_map() {
        assert_eq!(from_args(&args(&["game", "--map", "red_rover"])), Ok(None), "no flag: a normal run");
        assert_eq!(from_args(&args(&["game", "--mod", "m", "--try-weapon", "Gun_A", "--ship", "S"])), Ok(Some("Gun_A".into())));
        assert!(from_args(&args(&["game", "--try-weapon"])).is_err_and(|e| e.contains("takes a gun id")));
        assert!(from_args(&args(&["game", "--try-weapon", "--ship", "S"])).is_err(), "a flag is no gun id");
        for map in REFUSED {
            assert!(from_args(&args(&["game", "--try-weapon", "Gun_A", map, "1"])).is_err_and(|e| e.contains(map)), "{map}");
        }
    }

    fn lib() -> Library {
        let gun = |bullet: &str| {
            crate::data::gun_def(&serde_json::json!({
                "MuzzleSpeed": 100.0, "TimeBetweenBursts": 2.0, "BulletsPerBurst": 1, "DuringBurstReloadTime": 0.0,
                "MaximumRange_Range": 300.0, "LongRange_Range": 200.0, "EffectiveRange_Range": 100.0, "BulletAffectedByGravity": false,
                "HorizontalRotationSpeed": 1.0, "VerticalMinAngle": -0.1, "VerticalMaxAngle": 0.3, "VerticalRotationSpeed": 1.0,
                "MuzzleFlashEffect": "", "MaximumRange_AccuracyDeviation": 0.01, "LongRange_AccuracyDeviation": 0.01,
                "EffectiveRange_AccuracyDeviation": 0.01, "BulletTypeName_Primary": bullet, "Is PointDefense Gun": false,
                "Is TorpedoLauncher Gun": false, "SoundName": "", "SoundVolume": 1.0, "SoundMaxDistance": 100.0, "LobAngle": 0.0,
                "Is Lobbing Gun": false, "Can Be Fired While Cloaked": false, "Victory Point Cost": 1, "Exclusion Race": "None",
                "Mount Type": "Medium Mount", "EffectiveRange_RicochetFactor": 0.0, "LongRange_RicochetFactor": 0.0, "MaximumRange_RicochetFactor": 0.0,
                "visual": {"pivot": [0.0, 0.0, 0.0], "muzzles": [[0.0, 1.0, 0.0]]}
            }))
        };
        let mount = crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: 1.0, gun: "Gun_Cannon_Med".into(), bank: 1, parent: None };
        let armed = crate::data::Class { mounts: vec![mount], ..crate::data::Class::bare("Ship_Armed") };
        let boat = crate::data::Class { is_lifeboat: true, ..armed.clone() };
        let boat = crate::data::Class { name: "Ship_Boat".into(), ..boat };
        Library {
            classes: vec![armed, boat, crate::data::Class::bare("Ship_Bare")],
            guns: [("Gun_Cannon_Med".to_string(), gun("B")), ("Gun_Canister_Heavy".to_string(), gun("B"))].into(),
            bullets: default(),
            names: default(),
            clips: default(),
        }
    }

    #[test]
    fn an_unknown_gun_or_ship_is_refused_with_why() {
        let lib = lib();
        let targets = vec!["Ship_Bare".to_string()];
        assert_eq!(check(&lib, "Gun_Canister_Heavy", "Ship_Armed", &targets), Ok(()));
        let err = check(&lib, "Gun_Canister", "Ship_Armed", &targets).unwrap_err();
        assert!(err.contains("no such gun") && err.contains("did you mean Gun_Canister_Heavy?"), "{err}");
        assert!(check(&lib, "Gun_Nope", "Ship_Armed", &targets).is_err_and(|e| !e.contains("did you mean")));
        assert!(check(&lib, "Gun_Cannon_Med", "Ship_Nope", &targets).is_err_and(|e| e.contains("no ship class Ship_Nope")));
        assert!(check(&lib, "Gun_Cannon_Med", "Ship_Boat", &targets).is_err_and(|e| e.contains("lifeboat")));
        assert!(check(&lib, "Gun_Cannon_Med", "Ship_Bare", &targets).is_err_and(|e| e.contains("no gun mounts")));
        assert!(check(&lib, "Gun_Cannon_Med", "Ship_Armed", &["Ship_Gone".into()]).is_err_and(|e| e.contains("Ship_Gone")));
    }

    #[test]
    fn the_targets_sit_to_starboard_then_around() {
        assert!(target_spot(0).abs_diff_eq(Vec3::new(DISTANCE, 0.0, 0.0), 1e-3), "starboard (+x)");
        assert!(target_spot(1).abs_diff_eq(Vec3::new(0.0, 0.0, -DISTANCE), 1e-3), "ahead (-z)");
        assert!(target_spot(2).abs_diff_eq(Vec3::new(-DISTANCE, 0.0, 0.0), 1e-3), "port");
        assert!(target_spot(4).abs_diff_eq(Vec3::new(DISTANCE + 40.0, 0.0, 0.0), 1e-3), "a second ring");
    }
}
