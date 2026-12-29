//! A ship's weapon banks as the loader and the weapon panel see them (`authoring::effective_banks`, `authoring::panel_banks`), for a
//! `ship.json` value a tool holds. Nothing is drawn or written.

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

/// The weapon-panel slot a gun mount takes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GunBank {
    /// The mount's label (its key in `guns`).
    pub name: String,
    /// Bank number: `BankNN` is NN.
    pub bank: usize,
}

/// Each gun mount of the ship class `id` of `root` whose `ship.json` is `ship` (a merged value, or the file as a tool holds it, saved
/// or not, `extends` and all, resolved as [`super::class_kind`] does), in file order: its label and the bank the loader gives it, the
/// one its `bank` names, else the weapon-panel slot nearest the gun (`data/ships/derive.rs`, the loader's own code). A `bank` the
/// loader cannot read a number from counts as bank 0, as in the game (`--check-mod` reports it). Reads the class's model, draws nothing.
/// Errors (a [`super::Finding`] about `ships/<id>/ship.json`) are the loader's reading of the value (a mount with no `gun` or
/// `arc_deg`, a key of the wrong type).
pub fn effective_banks(root: &Path, id: &str, ship: &Value) -> Result<Vec<GunBank>, super::Finding> {
    banks_of(root, id, &super::classes::merged_class(root, id, ship)).map_err(|e| super::failure(&format!("ships/{id}/ship.json"), e))
}

fn banks_of(root: &Path, id: &str, merged: &Value) -> Result<Vec<GunBank>, String> {
    Ok(crate::data::effective_banks(root, id, merged)?.into_iter().map(|(name, bank)| GunBank { name, bank }).collect())
}

/// The banks the weapon panel and the Arms screen list for that ship ([`effective_banks`]), in the HUD's order and by the HUD's own
/// grouping (`combat::panel_banks`: a bank shows where its first mount that is not point defence comes, banks of only point-defence
/// guns not at all), each with the labels of every mount of the bank, in file order: the mounts a swap of the bank changes. Fixed banks
/// (torpedoes, mines: a `Non-Selectable` mount type, [`super::is_fixed_mount`]) are listed too, though the Arms screen offers them no
/// other gun. A mount whose gun `root`'s `data/weapons/guns.json` does not have counts as no point defence. Errors:
/// [`effective_banks`]'s, and the weapon tables' when they do not load (about no one file).
pub fn panel_banks(root: &Path, id: &str, ship: &Value) -> Result<Vec<(usize, Vec<String>)>, super::Finding> {
    let ship = super::classes::merged_class(root, id, ship);
    let banks = banks_of(root, id, &ship).map_err(|e| super::failure(&format!("ships/{id}/ship.json"), e))?;
    let (guns, _) = crate::data::try_load_weapons(root).map_err(|e| super::failure("", e))?;
    let point_defense = |label: &str| ship["guns"][label]["gun"].as_str().and_then(|g| guns.get(g)).is_some_and(|g| g.point_defense);
    let order = crate::combat::panel_banks(banks.iter().map(|b| (b.bank, point_defense(&b.name))));
    Ok(order.into_iter().map(|(bank, _)| (bank, banks.iter().filter(|b| b.bank == bank).map(|b| b.name.clone()).collect())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::derive::tests::model;
    use serde_json::json;

    fn gun(point_defense: bool) -> Value {
        json!({"MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 100, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "BulletTypeName_Primary": "B", "visual": {"pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1, "VerticalMinAngle": 0,
            "VerticalMaxAngle": 1, "Is PointDefense Gun": point_defense})
    }

    fn lib(guns: std::collections::HashMap<String, crate::data::GunDef>) -> crate::data::Library {
        crate::data::Library { classes: vec![], guns, bullets: Default::default(), names: Default::default(), clips: Default::default() }
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("procyon-banks-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("ships/Mod_Ship")).unwrap();
        std::fs::create_dir_all(root.join("data/weapons")).unwrap();
        std::fs::write(root.join("data/weapons/guns.json"), json!({"Gun": gun(false), "Lancer": gun(true)}).to_string()).unwrap();
        std::fs::write(root.join("data/weapons/bullets.json"), "{}").unwrap();
        std::fs::write(root.join("ships/Mod_Ship/model.glb"), model()).unwrap();
        root
    }

    #[test]
    fn banks_of_an_unsaved_value_are_the_loaders_and_the_panel_groups_them_as_the_hud_does() {
        let root = scratch("value");
        let saved = json!({"guns": {"Gun_A": {"gun": "Gun", "arc_deg": 60}, "Named": {"gun": "Gun", "arc_deg": 60, "pos": [0, 0, 1], "rot": [0, 0, 0], "bank": "Bank05"}}});
        std::fs::write(root.join("ships/Mod_Ship/ship.json"), saved.to_string()).unwrap();
        // the saved file: what the loader gives the class
        let (guns, _) = crate::data::try_load_weapons(&root).unwrap();
        let class = crate::data::try_load_class(&root, "Mod_Ship", &guns).unwrap();
        let loaded: Vec<usize> = class.mounts.iter().map(|m| m.bank).collect();
        let got = effective_banks(&root, "Mod_Ship", &saved).unwrap();
        assert_eq!(got.iter().map(|b| b.bank).collect::<Vec<_>>(), loaded);
        assert_eq!(got, [GunBank { name: "Gun_A".into(), bank: 0 }, GunBank { name: "Named".into(), bank: 5 }]);
        // an edited value, never saved: a third mount shares bank 5, a point-defence mount gets a bank of its own, a bank with no number is 0, a bare number is read as the loader reads it
        let edited = json!({"guns": {
            "Gun_A": {"gun": "Gun", "arc_deg": 60, "bank": "Bank5x"},
            "Named": {"gun": "Gun", "arc_deg": 60, "pos": [0, 0, 1], "rot": [0, 0, 0], "bank": "Bank05"},
            "Pd": {"gun": "Lancer", "arc_deg": 60, "pos": [0, 0, 1], "rot": [0, 0, 0], "bank": "Bank07"},
            "Third": {"gun": "Gun", "arc_deg": 60, "pos": [0, 0, 1], "rot": [0, 0, 0], "bank": "5"}}});
        let got: Vec<(String, usize)> = effective_banks(&root, "Mod_Ship", &edited).unwrap().into_iter().map(|b| (b.name, b.bank)).collect();
        assert_eq!(got, [("Gun_A".into(), 0), ("Named".into(), 5), ("Pd".into(), 7), ("Third".into(), 5)]);
        assert_eq!(panel_banks(&root, "Mod_Ship", &edited).unwrap(), [(0, vec!["Gun_A".to_string()]), (5, vec!["Named".into(), "Third".into()])]);
        // the HUD's grouping of the class the loader builds from the saved file is the same function
        assert_eq!(crate::combat::banks(&lib(guns), &class), [(0, 0), (5, 1)]);
        assert!(effective_banks(&root, "Mod_Ship", &json!({"guns": {"G": {"gun": "Gun"}}})).is_err(), "no arc_deg: the loader refuses it");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_panel_grouping_skips_point_defence_and_orders_by_first_mount() {
        let got = crate::combat::panel_banks([(3, true), (2, false), (3, false), (2, false), (9, true)]);
        assert_eq!(got, [(2, 1), (3, 2)]);
    }

    /// Every retail ship: the banks the API gives for its file are the ones the loader builds the class with.
    #[test]
    #[ignore = "needs imported assets"]
    fn retail_ships_banks_match_the_loader() {
        let Some(root) = super::super::base_assets() else { return };
        let (guns, _) = crate::data::try_load_weapons(&root).unwrap();
        for id in crate::data::ship_ids(&root) {
            let doc = super::super::read_merged(&root, &format!("ships/{id}/ship.json")).unwrap();
            let class = crate::data::try_load_class(&root, &id, &guns).unwrap();
            let got: Vec<usize> = effective_banks(&root, &id, &doc).unwrap().iter().map(|b| b.bank).collect();
            assert_eq!(got, class.mounts.iter().map(|m| m.bank).collect::<Vec<_>>(), "{id}");
            let lib = lib(guns.clone());
            let hud: Vec<usize> = crate::combat::banks(&lib, &class).into_iter().map(|(b, _)| b).collect();
            assert_eq!(panel_banks(&root, &id, &doc).unwrap().into_iter().map(|(b, _)| b).collect::<Vec<_>>(), hud, "{id}");
        }
    }
}
