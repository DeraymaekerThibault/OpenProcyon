use super::*;
use serde_json::json;

fn empty_library() -> Library {
    Library { classes: vec![], guns: HashMap::new(), bullets: HashMap::new(), names: HashMap::new(), clips: Default::default() }
}

/// A scratch asset folder, removed on drop.
struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("procyon-sim-digest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Scratch(root)
    }
    fn write(&self, rel: &str, v: &Value) {
        let p = self.0.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, v.to_string()).unwrap();
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn map() -> Value {
    json!({
        "name": "Made Up", "sky": "skybox_07", "music": "BTL_1", "lighting": {"ambient": [1, 1, 1]}, "world_half": 1000,
        "players": [{"name": "P1", "start": [0, 0, 0], "team": 0, "color": [1, 0, 0]}],
        "teams": [{"name_id": "T", "race": 1}],
        "nebulae": [{"name": "Cloud", "polygon": [[0, 0], [1, 1]], "sound_distance": 500}],
        "objects": [{"id": 1, "type": "Rock", "pos": [0, 0, 0]}]
    })
}

#[test]
fn drop_path_removes_a_key_in_every_element_and_leaves_the_rest() {
    let mut v = json!({"a": 1, "list": [{"c": 1, "d": 2}, {"c": 3}, 7], "o": {"c": 1}});
    drop_path(&mut v, &["list", "*", "c"]);
    drop_path(&mut v, &["a"]);
    drop_path(&mut v, &["missing", "*", "x"]);
    assert_eq!(v, json!({"list": [{"d": 2}, {}, 7], "o": {"c": 1}}));
}

#[test]
fn a_maps_looks_keep_its_digest_and_its_simulation_keys_a_new_one_included_change_it() {
    let s = Scratch::new("map");
    let digest = |m: &Value| {
        s.write("maps/m/map.json", m);
        sim_digests(&s.0, &empty_library(), None, "m")["map m"].clone()
    };
    let base = digest(&map());
    let mut looks = map();
    looks["sky"] = json!("skybox_22");
    looks["music"] = json!("BTL_2");
    looks["name"] = json!("Renamed");
    looks["lighting"] = json!({"ambient": [0.2, 0.2, 0.2]});
    looks["players"][0]["color"] = json!([0, 0, 1]);
    looks["teams"][0]["name_id"] = json!("U");
    looks["nebulae"][0]["sound_distance"] = json!(900);
    assert_eq!(digest(&looks), base, "looks only");
    for (path, value) in [
        ("/world_half", json!(1200)),
        ("/players/0/start", json!([5, 0, 0])),
        ("/players/0/team", json!(1)),
        ("/teams/0/race", json!(2)),
        ("/nebulae/0/polygon", json!([[0, 0], [2, 2]])),
        ("/objects/0/pos", json!([1, 0, 0])),
    ] {
        let mut m = map();
        *m.pointer_mut(path).unwrap() = value;
        assert_ne!(digest(&m), base, "{path} is simulation data");
    }
    let mut m = map();
    m["something_new"] = json!(true);
    assert_ne!(digest(&m), base, "a key nobody sorted counts as simulation data");
}

#[test]
fn the_tables_and_the_chosen_maps_rules_are_items_and_nothing_else_is() {
    let s = Scratch::new("tables");
    for rel in [
        "data/collision.json",
        "data/asteroids.json",
        "data/hud/speed.json",
        "data/render/look.json",
        "data/camera.json",
        "fx/MeteorStorm.json",
        "fx/ICEngine_Heavy.json",
        "maps/m/map.json",
        "maps/m/script.json",
        "maps/m/media.json",
        "maps/other/map.json",
    ] {
        s.write(rel, &json!({"x": 1}));
    }
    let keys: Vec<String> = sim_digests(&s.0, &empty_library(), None, "m").into_keys().collect();
    assert_eq!(keys, ["data/asteroids.json", "fx/MeteorStorm.json", "map m", "maps/m/script.json"], "collision is digested as loaded, not from the file");
    let before = sim_digests(&s.0, &empty_library(), None, "m");
    s.write("data/asteroids.json", &json!({"x": 2}));
    let after = sim_digests(&s.0, &empty_library(), None, "m");
    assert_ne!(before["data/asteroids.json"], after["data/asteroids.json"]);
    assert_eq!(before["fx/MeteorStorm.json"], after["fx/MeteorStorm.json"]);
    assert!(sim_digests(&s.0, &empty_library(), None, "").keys().all(|k| !k.contains("map")), "no map chosen, no map item");
}

/// The import's library, or None (skipped) without assets.
fn imported() -> Option<Library> {
    let root = crate::assets_dir();
    if crate::data::ship_ids(root).is_empty() {
        eprintln!("skipped: no imported ships");
        return None;
    }
    Some(Library::load(root))
}

#[test]
#[ignore = "needs imported assets"]
fn a_ships_looks_keep_its_digest_and_each_simulation_value_changes_it() {
    let Some(lib) = imported() else { return };
    let c = lib.classes.iter().find(|c| !c.sections.is_empty() && !c.mounts.is_empty() && !c.engines.is_empty()).expect("an armed ship with engines");
    let base = finish(|h| class(h, c));
    let mut looks = c.clone();
    looks.glb = "Other.glb".into();
    looks.engines[0].2 = "ICEngine_Heavy".into();
    looks.wake.clear();
    looks.explosion_fx = Some("Other".into());
    looks.engine_snd = [None, None, None];
    looks.display_name = Some("X".into());
    looks.icon = Some("X".into());
    looks.skirmish = !looks.skirmish;
    looks.ring *= 2.0;
    looks.sections[0].debris_fx = Some("Other".into());
    assert_eq!(finish(|h| class(h, &looks)), base, "looks only");
    let changes: [(&str, fn(&mut Class)); 10] = [
        ("section hp", |c| c.sections[0].hp += 1.0),
        ("section box", |c| c.sections[0].max.x += 1.0),
        ("geometry", |c| c.sections[0].tris.push([Vec3::ZERO; 3])),
        ("mass", |c| c.phys.mass += 1.0),
        ("mount arc", |c| c.mounts[0].arc += 0.1),
        ("mount gun", |c| c.mounts[0].gun.push('X')),
        ("sight", |c| c.sight += 1.0),
        ("points", |c| c.points += 1),
        ("crew", |c| c.crew[0] += 1),
        ("boarding points", |c| c.boarding_points.push(Vec3::ONE)),
    ];
    for (what, change) in changes {
        let mut s = c.clone();
        change(&mut s);
        assert_ne!(finish(|h| class(h, &s)), base, "{what}");
    }
}

#[test]
#[ignore = "needs imported assets"]
fn a_guns_and_a_bullets_looks_keep_their_digests_and_their_numbers_change_them() {
    let Some(lib) = imported() else { return };
    let (_, g) = lib.guns.iter().find(|(_, g)| g.muzzle_fx.is_some() && g.sound.is_some()).expect("a gun with a flash and a sound");
    let (_, b) = lib.bullets.iter().find(|(_, b)| !b.damage.is_empty()).expect("a bullet with damage");
    let (gun_base, bullet_base) = (finish(|h| gun(h, g)), finish(|h| bullet(h, b)));
    let mut looks = g.clone();
    looks.muzzle_fx = None;
    looks.sound = None;
    assert_eq!(finish(|h| gun(h, &looks)), gun_base);
    let mut looks = b.clone();
    looks.glb = None;
    looks.hit_fx = Some("Other".into());
    looks.bullet_fx = None;
    looks.impact_snd.clear();
    looks.travel_snd = None;
    looks.decal = Some(2);
    assert_eq!(finish(|h| bullet(h, &looks)), bullet_base);
    let mut s = g.clone();
    s.reload += 1.0;
    assert_ne!(finish(|h| gun(h, &s)), gun_base, "reload");
    let mut s = g.clone();
    s.range[0] += 1.0;
    assert_ne!(finish(|h| gun(h, &s)), gun_base, "range");
    let mut s = b.clone();
    s.damage.values_mut().next().unwrap()[1] += 1.0;
    assert_ne!(finish(|h| bullet(h, &s)), bullet_base, "damage");
    let mut s = b.clone();
    s.lifetime += 1.0;
    assert_ne!(finish(|h| bullet(h, &s)), bullet_base, "lifetime");
}

/// The bundled mods through the real overlay: the looks-only ones keep every digest of every map; `silver-skirmish` changes its
/// ship's (its points).
#[test]
#[ignore = "needs imported assets"]
fn the_bundled_looks_only_mods_keep_every_digest() {
    let Some(lib) = imported() else { return };
    let base_root = crate::assets_dir();
    let maps: Vec<String> = std::fs::read_dir(base_root.join("maps")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    // The library and the tables once, then each map's own items (with an empty library, to keep it quick).
    let all = |root: &Path, lib: &Library| {
        let mut out = sim_digests(root, lib, None, "");
        for m in &maps {
            out.extend(sim_digests(root, &empty_library(), None, m).into_iter().filter(|(k, _)| k.starts_with("map")));
        }
        [out]
    };
    let vanilla = all(base_root, &lib);
    let mods = Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
    // The looks-only mods stacked in one overlay (building one takes seconds), and the gameplay one on its own.
    let cases: [(&[&str], &[&str]); 2] = [(&["faction-colors", "remaster", "free-camera", "game-speed"], &[]), (&["silver-skirmish"], &["ship Ship_Pirate_Silver"])];
    for (names, changes) in cases {
        let out = std::env::temp_dir().join(format!("procyon-sim-digest-mod-{}-{}", names[0], std::process::id()));
        crate::modding::overlay_into(base_root, &names.iter().map(|n| mods.join(n)).collect::<Vec<_>>(), &out).unwrap();
        let modded = all(&out, &Library::load(&out));
        let _ = std::fs::remove_dir_all(&out);
        for (v, m) in vanilla.iter().zip(&modded) {
            let differ: std::collections::BTreeSet<&String> = v.keys().chain(m.keys()).filter(|k| v.get(*k) != m.get(*k)).collect();
            assert_eq!(differ.into_iter().map(String::as_str).collect::<Vec<_>>(), changes, "{names:?}");
        }
    }
}

/// The loaded collision shapes digest alike on every load (their map's hash order differs between loads).
#[test]
#[ignore = "needs imported assets"]
fn the_collision_shapes_digest_alike_on_every_load() {
    use bevy::prelude::FromWorld;
    if !crate::assets_dir().join("data/collision.json").is_file() {
        eprintln!("skipped: no imported data/collision.json");
        return;
    }
    let load = || crate::collision::Shapes::from_world(&mut bevy::prelude::World::new());
    let (a, b) = (load(), load());
    assert_eq!(a.digest(), b.digest());
}

#[test]
fn an_items_origin_is_every_mod_whose_own_files_hold_it_in_load_order() {
    let s = Scratch::new("origins");
    let (a, b) = (s.0.join("hulls"), s.0.join("guns"));
    s.write("hulls/mod.json", &json!({"name": "Hulls", "version": "1.0"}));
    s.write("hulls/ships/Ship_A/ship.json", &json!({"extends": "Ship_A", "points": 9}));
    s.write("hulls/ships/Ship_B/names.json", &json!(["Bea"]));
    s.write("hulls/data/weapons/guns.json", &json!({"set": {"/Gun_Long/reload": 4}}));
    s.write("guns/data/weapons/guns.json", &json!({"Gun_Long": {"reload": 5}}));
    s.write("guns/data/weapons/bullets.json", &json!({"Shot": {}}));
    s.write("guns/data/crew.json", &json!({}));
    s.write("guns/maps/m/map.json", &json!({}));
    let items: Vec<String> =
        ["ship Ship_A", "ship Ship_B", "names Ship_B", "gun Gun_Long", "gun Gun_LongBow", "bullet Shot", "data/crew.json", "data/asteroids.json", "map m", "maps/m/script.json"]
            .map(String::from)
            .into();
    let got = origins(&items, &[a, b]);
    let want: BTreeMap<String, String> = [
        ("ship Ship_A", "mod \"Hulls\" 1.0"),
        ("ship Ship_B", "mod \"Hulls\" 1.0"),
        ("names Ship_B", "mod \"Hulls\" 1.0"),
        ("gun Gun_Long", "mod \"Hulls\" 1.0, then mod \"guns\""),
        ("bullet Shot", "mod \"guns\""),
        ("data/crew.json", "mod \"guns\""),
        ("map m", "mod \"guns\""),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    assert_eq!(got, want, "a mod without mod.json is named by its folder; Gun_LongBow is not Gun_Long; untouched items are the base import's");
}
