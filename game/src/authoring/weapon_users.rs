//! What references a gun or a bullet (`authoring::weapon_users_among`): every place of a merged asset tree that names an entry of
//! `data/weapons/guns.json` or `bullets.json`, read as the loader and the checks read them. Nothing is written.

use std::path::Path;

use serde_json::Value;

use crate::rules::check::JsonPath;

/// Which weapons table an entry is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponTable {
    /// `data/weapons/guns.json`.
    Guns,
    /// `data/weapons/bullets.json`.
    Bullets,
}

impl WeaponTable {
    /// The table's file, relative to the asset root.
    pub fn rel(self) -> &'static str {
        match self {
            WeaponTable::Guns => crate::data::GUNS,
            WeaponTable::Bullets => crate::data::BULLETS,
        }
    }
}

/// How a place uses the entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponUseKind {
    /// A ship class fits the gun on a mount (`ships/<id>/ship.json` `guns.<mount>.gun`); `owner` is the class id.
    Mount,
    /// A gun fires the bullet (one of [`crate::data::BULLET_KEYS`], after the gun's `extends` is resolved); `owner` is the gun.
    Fires,
    /// A mission's or script's Arms screen offers the gun (`arms_pool`); `owner` is the map id, `file` its `mission.json` or
    /// `script.json`.
    ArmsPool,
    /// The mission's or script's dragons breathe the bullet (`environment.dragon.gun.bullet`, or the engine's default when the mission
    /// places dragons and names none); `owner` is the map id.
    Dragon,
    /// A map lays the bullet as a mine (`maps/<id>/map.json` `mines[].type`); `owner` is the map id.
    Mine,
    /// A mission or skirmish script lays the bullet as mines (`OP Place Mines`, its `Bullet`, or the field's default when the action
    /// leaves it out); `owner` is the map id, `file` its `mission.json` or `script.json`.
    RuleMine,
    /// Another entry of the same table `extends` it; `owner` is that entry.
    Extends,
    /// A bullet splits into it (a `cluster` entry's `bullet`, after `extends` is resolved; a `kind` `NovaMortar` bullet without
    /// `cluster` splits into the Nova mortar's secondary); `owner` is that bullet.
    Cluster,
    /// `data/ai/weapons.json` names the gun (`true` lets computer captains fit it, `false` forbids it); `owner` is empty.
    ComputerGuns,
}

/// One place that names a gun or bullet ([`weapon_users_among`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponUse {
    pub kind: WeaponUseKind,
    /// The ship class, gun, map or entry that holds the reference (see [`WeaponUseKind`]).
    pub owner: String,
    /// The file, relative to the root, `/` separators (`ships/Ship_A/ship.json`).
    pub file: String,
    /// The JSON pointer of the reference in that file (`/guns/Mount_1/gun`). Where the file does not write the name itself, the
    /// nearest place that has it: for a [`WeaponUseKind::RuleMine`] that relies on the default, the action; for a
    /// [`WeaponUseKind::Fires`] inherited through `extends`, the gun entry; for a [`WeaponUseKind::Dragon`] default, `/environment`.
    pub pointer: String,
}

/// Every place of `root` (an overlay [`super::overlay_into`] built, or the imported assets) that names the entry `name` of `table`,
/// in a stable order (classes and maps sorted, a file's entries in the file's order): for a gun, the ship classes' mounts, the
/// `arms_pool` of each map's `mission.json` / `script.json`, then entries that extend it, then `data/ai/weapons.json`; for a bullet,
/// the guns that fire it (their `extends` resolved as the loader resolves it), the bullets that split into it, the maps' mines, and the dragons and `OP Place Mines`
/// actions of their `mission.json` / `script.json`, then entries that extend it. What deleting or renaming the entry would break; empty when nothing
/// names it.
///
/// `read(rel)` may give a file's contents instead of the one in `root` (`None`: read the file); like `root`'s files, the contents
/// must be the merged file (an `extends` diff resolved, a weapons table merged over the lower layers). The ship classes and maps
/// looked at are the folders of `root` plus `classes` and `maps` (ids): a class or map the tool holds but has not saved yet, whose
/// files `read` gives (`ships/<id>/ship.json`, `maps/<id>/map.json`, `mission.json`, `script.json`). Ids that are also folders of
/// `root` count once; the order stays sorted by id.
pub fn weapon_users_among(root: &Path, read: &dyn Fn(&str) -> Option<Value>, classes: &[String], maps: &[String], table: WeaponTable, name: &str) -> Vec<WeaponUse> {
    let with = |mut ids: Vec<String>, extra: &[String]| {
        ids.extend(extra.iter().cloned());
        ids.sort();
        ids.dedup();
        ids
    };
    let (class_ids, map_ids) = (with(crate::data::ship_ids(root), classes), with(map_ids(root), maps));
    let doc = |rel: &str| read(rel).or_else(|| crate::data::try_json(&root.join(rel))).unwrap_or(Value::Null);
    let mut out = vec![];
    let mut push = |kind, owner: &str, file: &str, path: JsonPath| out.push(WeaponUse { kind, owner: owner.into(), file: file.into(), pointer: path.pointer() });
    match table {
        WeaponTable::Guns => {
            for id in &class_ids {
                let file = format!("ships/{id}/ship.json");
                for (mount, m) in doc(&file)["guns"].as_object().into_iter().flatten() {
                    if m["gun"].as_str() == Some(name) {
                        push(WeaponUseKind::Mount, id, &file, JsonPath::from("guns").key(mount.as_str()).key("gun"));
                    }
                }
            }
            for id in &map_ids {
                for script in ["mission.json", "script.json"] {
                    let file = format!("maps/{id}/{script}");
                    for (i, gun) in doc(&file)["arms_pool"].as_array().into_iter().flatten().enumerate() {
                        if gun.as_str() == Some(name) {
                            push(WeaponUseKind::ArmsPool, id, &file, JsonPath::from("arms_pool").index(i));
                        }
                    }
                }
            }
        }
        WeaponTable::Bullets => {
            let guns = WeaponTable::Guns.rel();
            let written = doc(guns);
            let mut table = written.as_object().cloned().unwrap_or_default();
            crate::data::resolve_entries(guns, &mut table);
            for (gun, entry) in &table {
                for key in crate::data::BULLET_KEYS {
                    if entry[key].as_str() == Some(name) {
                        // inherited: the entry, since the key is not written in it
                        let at = JsonPath::default().key(gun.as_str());
                        let at = if written[gun.as_str()].get(key).is_some() { at.key(key) } else { at };
                        push(WeaponUseKind::Fires, gun, guns, at);
                    }
                }
            }
            let bullets = WeaponTable::Bullets.rel();
            let written = doc(bullets);
            let mut table = written.as_object().cloned().unwrap_or_default();
            crate::data::resolve_entries(bullets, &mut table);
            for (bullet, entry) in &table {
                let at = JsonPath::default().key(bullet.as_str());
                match entry["cluster"].as_array() {
                    Some(list) => {
                        for (i, _) in list.iter().enumerate().filter(|(_, c)| c["bullet"].as_str() == Some(name)) {
                            // inherited: the entry, since the list is not written in it
                            let here = written[bullet.as_str()].get("cluster").is_some();
                            push(WeaponUseKind::Cluster, bullet, bullets, if here { at.clone().key("cluster").index(i).key("bullet") } else { at.clone() });
                        }
                    }
                    None if entry["kind"] == "NovaMortar" && crate::data::Separation::nova().bullet == name => push(WeaponUseKind::Cluster, bullet, bullets, at),
                    None => {}
                }
            }
            let place_mines = crate::rules::schema::lookup(crate::rules::schema::Role::Action, "OP Place Mines");
            let default = place_mines.and_then(|d| d.fields.iter().find(|f| f.name == "Bullet")).map_or("", |f| f.default);
            for id in &map_ids {
                let file = format!("maps/{id}/map.json");
                for (i, m) in doc(&file)["mines"].as_array().into_iter().flatten().enumerate() {
                    if m["type"].as_str() == Some(name) {
                        push(WeaponUseKind::Mine, id, &file, JsonPath::from("mines").index(i).key("type"));
                    }
                }
                for script in ["mission.json", "script.json"] {
                    let file = format!("maps/{id}/{script}");
                    let mission = doc(&file);
                    let env = &mission["environment"];
                    match env["dragon"]["gun"]["bullet"].as_str() {
                        Some(b) if b == name => push(WeaponUseKind::Dragon, id, &file, JsonPath::from("environment").key("dragon").key("gun").key("bullet")),
                        None if crate::dragons::BREATH == name && env["dragons"].as_array().is_some_and(|l| !l.is_empty()) => {
                            push(WeaponUseKind::Dragon, id, &file, JsonPath::from("environment"))
                        }
                        _ => {}
                    }
                    for (r, rule) in mission["rules"].as_array().into_iter().flatten().enumerate() {
                        for (a, action) in rule["actions"].as_array().into_iter().flatten().enumerate() {
                            if action["Type"].as_str() != Some("OP Place Mines") {
                                continue;
                            }
                            let at = JsonPath::from("rules").index(r).key("actions").index(a);
                            match action["Bullet"].as_str().filter(|b| !b.is_empty()) {
                                Some(b) if b == name => push(WeaponUseKind::RuleMine, id, &file, at.key("Bullet")),
                                None if default == name => push(WeaponUseKind::RuleMine, id, &file, at),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    let file = table.rel();
    for (entry, v) in doc(file).as_object().into_iter().flatten() {
        if v["extends"].as_str() == Some(name) {
            push(WeaponUseKind::Extends, entry, file, JsonPath::default().key(entry.as_str()).key("extends"));
        }
    }
    if table == WeaponTable::Guns {
        let file = "data/ai/weapons.json";
        if doc(file).get(name).is_some() {
            push(WeaponUseKind::ComputerGuns, "", file, JsonPath::default().key(name));
        }
    }
    out
}

/// The map folders of `root`, sorted.
fn map_ids(root: &Path) -> Vec<String> {
    let mut maps: Vec<String> = std::fs::read_dir(root.join("maps")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
    maps.sort();
    maps
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_place_that_names_a_gun_or_bullet() {
        let root = std::env::temp_dir().join(format!("procyon-weapon-users-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |rel: &str, v: Value| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v.to_string()).unwrap();
        };
        put("ships/A/ship.json", json!({"guns": {"M2": {"gun": "G"}, "M1": {"gun": "G"}, "M3": {"gun": "H"}}}));
        put("ships/B/ship.json", json!({"guns": {"M1": {"gun": "H"}}}));
        put(
            "data/weapons/guns.json",
            json!({"$schema": "x", "G": {"BulletTypeName_Primary": "B", "BulletTypeName_Secondary": "Hook"}, "G2": {"extends": "G"}, "H": {"BulletTypeName_Primary": "C"}}),
        );
        put(
            "data/weapons/bullets.json",
            json!({"B": {}, "B2": {"extends": "B"}, "Bullet_StarMine_Med": {}, "P": {"cluster": [{"bullet": "X"}, {"bullet": "B"}]}, "P2": {"extends": "P"}, "N": {"kind": "NovaMortar"}}),
        );
        put("data/ai/weapons.json", json!({"G": false}));
        put("maps/m/map.json", json!({"mines": [{"type": "X"}, {"type": "B", "id": 2}]}));
        put(
            "maps/m/mission.json",
            json!({"arms_pool": ["H", "G"], "rules": [{"actions": [{"Type": "OP Place Mines", "Bullet": "B"}, {"Type": "OP Place Mines"}, {"Type": "Set Flag Action"}]}]}),
        );
        put("maps/d/script.json", json!({"environment": {"dragons": [{"id": 1}]}}));
        put("maps/e/mission.json", json!({"environment": {"dragon": {"gun": {"bullet": "B"}}, "dragons": [{"id": 1}]}}));
        let found = |table, name| weapon_users_among(&root, &|_| None, &[], &[], table, name).into_iter().map(|u| (u.kind, u.owner, u.file, u.pointer)).collect::<Vec<_>>();
        let s = String::from;
        use WeaponUseKind::*;
        assert_eq!(
            found(WeaponTable::Guns, "G"),
            [
                (Mount, s("A"), s("ships/A/ship.json"), s("/guns/M2/gun")),
                (Mount, s("A"), s("ships/A/ship.json"), s("/guns/M1/gun")),
                (ArmsPool, s("m"), s("maps/m/mission.json"), s("/arms_pool/1")),
                (Extends, s("G2"), s("data/weapons/guns.json"), s("/G2/extends")),
                (ComputerGuns, s(""), s("data/ai/weapons.json"), s("/G")),
            ]
        );
        assert_eq!(found(WeaponTable::Guns, "H").len(), 3);
        let guns = s("data/weapons/guns.json");
        assert_eq!(
            found(WeaponTable::Bullets, "B"),
            [
                (Fires, s("G"), guns.clone(), s("/G/BulletTypeName_Primary")),
                (Fires, s("G2"), guns.clone(), s("/G2")),
                (Cluster, s("P"), s("data/weapons/bullets.json"), s("/P/cluster/1/bullet")),
                (Cluster, s("P2"), s("data/weapons/bullets.json"), s("/P2")),
                (Dragon, s("e"), s("maps/e/mission.json"), s("/environment/dragon/gun/bullet")),
                (Mine, s("m"), s("maps/m/map.json"), s("/mines/1/type")),
                (RuleMine, s("m"), s("maps/m/mission.json"), s("/rules/0/actions/0/Bullet")),
                (Extends, s("B2"), s("data/weapons/bullets.json"), s("/B2/extends")),
            ]
        );
        assert_eq!(found(WeaponTable::Bullets, "Hook").len(), 2, "the second bullet counts, inherited too");
        assert_eq!(
            found(WeaponTable::Bullets, "Bullet_NovaMortar_Secondary"),
            [(Cluster, s("N"), s("data/weapons/bullets.json"), s("/N"))],
            "a Nova mortar without `cluster` splits into its secondary"
        );
        assert_eq!(
            found(WeaponTable::Bullets, crate::dragons::BREATH),
            [(Dragon, s("d"), s("maps/d/script.json"), s("/environment"))],
            "dragons that name no bullet breathe the default"
        );
        assert_eq!(found(WeaponTable::Bullets, "Bullet_StarMine_Med"), [(RuleMine, s("m"), s("maps/m/mission.json"), s("/rules/0/actions/1"))], "the action's default");
        assert!(found(WeaponTable::Guns, "Nobody").is_empty());
        // unsaved contents win over the folder
        let edited = json!({"guns": {"M9": {"gun": "Z"}}});
        let read = |rel: &str| (rel == "ships/B/ship.json").then(|| edited.clone());
        assert_eq!(weapon_users_among(&root, &read, &[], &[], WeaponTable::Guns, "Z")[0].pointer, "/guns/M9/gun");
        assert!(weapon_users_among(&root, &read, &[], &[], WeaponTable::Guns, "H").iter().all(|u| u.owner != "B"));
        // unsaved new class and map folders count when the caller names them
        let new_ship = json!({"guns": {"M1": {"gun": "Z"}}});
        let new_mission = json!({"arms_pool": ["Z"]});
        let read = |rel: &str| match rel {
            "ships/New/ship.json" => Some(new_ship.clone()),
            "maps/new/mission.json" => Some(new_mission.clone()),
            _ => None,
        };
        assert!(weapon_users_among(&root, &read, &[], &[], WeaponTable::Guns, "Z").is_empty(), "not folders of the root");
        let among = weapon_users_among(&root, &read, &[s("New"), s("A")], &[s("new")], WeaponTable::Guns, "Z");
        assert_eq!(
            among.into_iter().map(|u| (u.kind, u.owner, u.file)).collect::<Vec<_>>(),
            [(Mount, s("New"), s("ships/New/ship.json")), (ArmsPool, s("new"), s("maps/new/mission.json"))]
        );
        let twice = weapon_users_among(&root, &|_| None, &[s("A")], &[s("m")], WeaponTable::Guns, "G");
        assert_eq!(twice.len(), 5, "an id that is also a folder counts once");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_bullet_keys_are_the_loaders() {
        let all = crate::data::schemas();
        let guns = &all.iter().find(|(n, _)| *n == "guns.schema.json").unwrap().1;
        let mut keys: Vec<&str> = guns["$defs"]["entry"]["properties"].as_object().unwrap().keys().map(String::as_str).filter(|k| k.starts_with("BulletTypeName")).collect();
        keys.sort();
        assert_eq!(keys, crate::data::BULLET_KEYS);
    }
}
