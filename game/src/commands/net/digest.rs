//! The simulation data digest of a network match (#750 phase 1 A). Two machines may play together when the data their simulations
//! read agrees, whatever else differs: one digest per item, of what was loaded after the mod overlay, never of whole files or of the
//! mod list. So a looks-only mod (a render profile, engine colours, a sky) never refuses a join, and every value that steers the
//! simulation is covered, so a difference is refused instead of desyncing.
//!
//! Items: each resolved ship class (`ship <id>`: stats, sections, geometry, mounts, crew), each gun (`gun <id>`) and bullet
//! (`bullet <id>`), each ship type's name pool (`names <id>`), the chosen map's simulation part (`map <id>`) with its script and
//! rules, and each shared table the simulation reads (by its path). The records are taken apart field by field with no `..`: a new
//! field does not compile until it is sorted into the digest or into the looks. When unsure, a field counts as simulation, which can
//! only refuse a join that would have worked, never let through one that desyncs. PROVISIONAL: the split below was read from which
//! modules use each field (2026-11-29); the rule is #750 section 3.
//!
//! Checked 2026-12-01 (#750 O), every data file the game reads outside the views: the ones not digested are presentation only. Black
//! holes' `fx/BlackHoleRibbons_*` are their drawn ribbons (the pull is in code, keyed on the map's terrain); a nebula's
//! `fx/<effect>.json` and mesh shape its drawn cloud (the drift that carries its volume follows `fx/MeteorStorm.json`, digested);
//! `data/crew_nodes.json` places scenery crews for the deckhands view, `data/lights.json` lights on scenery (`lamps.rs`); a map's `media.json` holds lines, end messages and labels;
//! `data/hud/*`, `data/camera.json`, `data/decals.json`, `data/island_sounds.json`, `data/mesh_effects.json`, `data/fx/*` and the
//! user settings are the view's (the effect detail setting scales particles on the view's random stream, `fx::FxRng`; difficulty
//! has no effect in a match). Each ship's `ships/<id>/docks.json` is digested with the ship, `data/docks.json` with the tables.
use super::hello::digest_value;
use crate::commands::desync::Fnv;
use crate::data::{BeamDef, BulletDef, Class, Destruct, GunDef, Library, Mount, Payload, Physics, Section};
use bevy::math::{Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// Shared tables of the simulation, by their path in the asset folder. Every key of each is simulation data, so the merged file's
/// meaning is its digest. `fx/MeteorStorm.json`: a nebula's meteors fly only when that effect loads. `data/collision.json` is digested
/// as loaded (`collision::Shapes`), not from the file: it is far the largest.
const TABLES: &[&str] = &["data/docks.json", "data/crew.json", "data/asteroids.json", "data/nebula.json", "data/boarding.json", "data/animations.json", "fx/MeteorStorm.json"];

/// The map files whose every key is simulation data (the rules and the script of placed ships).
const MAP_FILES: &[&str] = &["script.json", "mission.json"];

/// The keys of `map.json` only the presentation and the menus read (`*` = every element of a list). Every other key, a new one
/// included, is simulation data.
const MAP_LOOKS: &[&str] = &[
    "$schema",
    "id",
    "name",
    "description",
    "name_id",
    "desc_id",
    "skirmish",
    "sky",
    "music",
    "backdrop",
    "lighting",
    "islands_make_sounds",
    "ship_names",
    "players/*/color",
    "teams/*/name_id",
    "nebulae/*/sound_distance",
];

/// The digests of everything the simulation reads: the loaded `lib` and collision `shapes`, and under the asset folder `root` the
/// other shared tables and map `map`'s simulation part (none when `map` is empty). Keyed by item (`ship Ship_Navy_Cutter`,
/// `map red_rover`, `data/collision.json`).
pub fn sim_digests(root: &Path, lib: &Library, shapes: Option<&crate::collision::Shapes>, map: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(s) = shapes {
        out.insert("data/collision.json".into(), format!("{:016x}", s.digest()));
    }
    for c in &lib.classes {
        out.insert(format!("ship {}", c.name), finish(|h| class(h, c)));
        let docks = format!("ships/{}/docks.json", c.name);
        if let Some(d) = file(root, &docks) {
            out.insert(docks, d);
        }
    }
    for (name, g) in &lib.guns {
        out.insert(format!("gun {name}"), finish(|h| gun(h, g)));
    }
    for (name, b) in &lib.bullets {
        out.insert(format!("bullet {name}"), finish(|h| bullet(h, b)));
    }
    for (kind, pool) in &lib.names {
        out.insert(format!("names {kind}"), finish(|h| h.list(pool, |h, n| h.s(n))));
    }
    for t in TABLES {
        if let Some(d) = file(root, t) {
            out.insert((*t).into(), d);
        }
    }
    // The map id may come from the network (a host's `lobby_open`): only an id, never a path (#833 Security).
    if super::discovery::is_map_id(map) {
        if let Some(mut v) = crate::data::try_json(&root.join(format!("maps/{map}/map.json"))) {
            MAP_LOOKS.iter().for_each(|p| drop_path(&mut v, &p.split('/').collect::<Vec<_>>()));
            out.insert(format!("map {map}"), digest_value(&v));
        }
        for f in MAP_FILES {
            let rel = format!("maps/{map}/{f}");
            if let Some(d) = file(root, &rel) {
                out.insert(rel, d);
            }
        }
    }
    out
}

/// One digest of all the items of `data` (a hello's: item -> digest, a mod's source mark ignored): what the game list compares
/// (`discovery`), where the join check compares item by item.
pub fn summary(data: &BTreeMap<String, String>) -> String {
    let mut h = Fnv::new();
    for (item, digest) in data {
        for part in [item.as_str(), digest.split('@').next().unwrap_or_default()] {
            h.word(part.len() as u64);
            h.bytes(part.as_bytes());
        }
    }
    format!("{:016x}", h.0)
}

/// Whether the simulation digest may read the asset file `rel` (relative to the asset folder): ships (their geometry may come from
/// the model), the `data/` tables, the maps' JSON files and the meteor storm effect. A sim-only overlay (`mod_changes`) links these.
pub fn sim_path(rel: &Path) -> bool {
    let mut parts = rel.components().map(|c| c.as_os_str().to_string_lossy());
    match parts.next().as_deref() {
        Some("ships" | "data") => true,
        Some("maps") => rel.extension().is_some_and(|e| e == "json"),
        Some("fx") => parts.next().as_deref() == Some("MeteorStorm.json") && parts.next().is_none(),
        _ => false,
    }
}

/// The digests of every item the asset folder `root` holds, for every map in it (`sim_digests` of each), with the library `lib` read
/// from it. Collision is left out (it is digested as loaded in a match; `mod_changes` compares its file).
pub fn all_digests(root: &Path, lib: &Library) -> BTreeMap<String, String> {
    let none = Library { classes: vec![], guns: HashMap::new(), bullets: HashMap::new(), names: HashMap::new(), clips: Default::default() };
    let mut out = sim_digests(root, lib, None, "");
    let maps = std::fs::read_dir(root.join("maps")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    for m in maps {
        out.extend(sim_digests(root, &none, None, &m).into_iter().filter(|(k, _)| k.starts_with("map")));
    }
    out
}

/// Who supplied each item of `items` that a mod changed: the mods among `mods` (folders, in load order) whose own files hold it, as
/// `mod "<name>" <version>` (joined with `, then ` when several stack). An item no mod holds is the base import's and is not listed.
/// A mod holds a ship when it has the ship's folder, a gun or bullet when its weapons table names it (as a key, or in a `set`
/// pointer), any other item when it has the item's file.
pub fn origins<'a>(items: impl IntoIterator<Item = &'a String>, mods: &[std::path::PathBuf]) -> BTreeMap<String, String> {
    let names: Vec<String> = mods.iter().map(|m| mod_label(m)).collect();
    let tables: Vec<[Option<Value>; 2]> = mods.iter().map(|m| ["guns", "bullets"].map(|t| crate::data::try_json(&m.join(format!("data/weapons/{t}.json"))))).collect();
    let names_key = |table: &Value, key: &str| {
        table.get(key).is_some() || table["set"].as_object().is_some_and(|set| set.keys().any(|p| p == &format!("/{key}") || p.starts_with(&format!("/{key}/"))))
    };
    let mut out = BTreeMap::new();
    for item in items {
        let holds = |i: usize| {
            let m = &mods[i];
            match item.split_once(' ') {
                Some(("ship", id)) => m.join("ships").join(id).is_dir(),
                Some(("names", id)) => m.join(format!("ships/{id}/names.json")).is_file(),
                Some(("gun", id)) => tables[i][0].as_ref().is_some_and(|t| names_key(t, id)),
                Some(("bullet", id)) => tables[i][1].as_ref().is_some_and(|t| names_key(t, id)),
                Some(("map", id)) => m.join(format!("maps/{id}/map.json")).is_file(),
                _ => m.join(item).is_file(),
            }
        };
        let by: Vec<&str> = (0..mods.len()).filter(|&i| holds(i)).map(|i| names[i].as_str()).collect();
        if !by.is_empty() {
            out.insert(item.clone(), by.join(", then "));
        }
    }
    out
}

/// The items switching mod `dir` on changes, laid over the base import `base` alone in the scratch folder `scratch` (only the files
/// the simulation reads, `sim_path`), against `base_digests` (`all_digests` of the base). Empty: the mod changes only looks. An error
/// when its data does not load on the base alone (it may need another mod).
pub fn mod_changes(base: &Path, base_digests: &BTreeMap<String, String>, dir: &Path, scratch: &Path) -> Result<Vec<String>, String> {
    crate::modding::overlay_some_into(base, &[dir.to_path_buf()], scratch, &sim_path)?;
    let modded = Library::read(scratch).map(|lib| all_digests(scratch, &lib));
    let _ = std::fs::remove_dir_all(scratch);
    let modded = modded?;
    let mut out: Vec<String> = base_digests.keys().chain(modded.keys()).filter(|k| base_digests.get(*k) != modded.get(*k)).cloned().collect();
    out.sort();
    out.dedup();
    let collision = "data/collision.json";
    if let Ok(own) = std::fs::read(dir.join(collision))
        && std::fs::read(base.join(collision)).ok().is_none_or(|b| b != own)
    {
        out.push(collision.into());
    }
    Ok(out)
}

/// A mod folder as a refusal names it: `mod "<mod.json name>" <version>`, or its folder name.
fn mod_label(dir: &Path) -> String {
    let meta = crate::data::try_json(&dir.join("mod.json")).unwrap_or_default();
    let text = |k: &str| meta[k].as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let name = text("name").or_else(|| dir.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
    match text("version") {
        Some(v) => format!("mod \"{name}\" {v}"),
        None => format!("mod \"{name}\""),
    }
}

/// The digest of the JSON file `rel` under `root`, if it is there and parses.
fn file(root: &Path, rel: &str) -> Option<String> {
    crate::data::try_json(&root.join(rel)).map(|v| digest_value(&v))
}

/// Removes the key at `path` from `v` (`*` steps into every element of a list).
pub(super) fn drop_path(v: &mut Value, path: &[&str]) {
    match (path, v) {
        ([], _) => {}
        (["*", rest @ ..], Value::Array(a)) => a.iter_mut().for_each(|e| drop_path(e, rest)),
        ([key], Value::Object(o)) => {
            o.remove(*key);
        }
        ([key, rest @ ..], Value::Object(o)) => {
            if let Some(e) = o.get_mut(*key) {
                drop_path(e, rest);
            }
        }
        _ => {}
    }
}

/// Feeds values into the digest: each by its bits, strings and lists with their lengths, absent values tagged.
struct H(Fnv);

impl H {
    fn u(&mut self, x: u64) {
        self.0.word(x);
    }
    fn b(&mut self, x: bool) {
        self.u(u64::from(x));
    }
    fn f(&mut self, x: f32) {
        self.u(u64::from(x.to_bits()));
    }
    fn s(&mut self, x: &str) {
        self.u(x.len() as u64);
        self.0.bytes(x.as_bytes());
    }
    fn v3(&mut self, v: Vec3) {
        v.to_array().into_iter().for_each(|x| self.f(x));
    }
    fn q(&mut self, q: Quat) {
        q.to_array().into_iter().for_each(|x| self.f(x));
    }
    fn opt<T>(&mut self, o: &Option<T>, f: impl FnOnce(&mut Self, &T)) {
        self.b(o.is_some());
        if let Some(x) = o {
            f(self, x);
        }
    }
    fn list<T>(&mut self, xs: &[T], mut f: impl FnMut(&mut Self, &T)) {
        self.u(xs.len() as u64);
        xs.iter().for_each(|x| f(self, x));
    }
    /// A map in key order, so two loads agree whatever their hash order.
    fn map<V>(&mut self, m: &HashMap<String, V>, mut f: impl FnMut(&mut Self, &V)) {
        let mut keys: Vec<&String> = m.keys().collect();
        keys.sort();
        self.u(keys.len() as u64);
        for k in keys {
            self.s(k);
            f(self, &m[k]);
        }
    }
}

fn finish(f: impl FnOnce(&mut H)) -> String {
    let mut h = H(Fnv::new());
    f(&mut h);
    format!("{:016x}", h.0.0)
}

fn class(h: &mut H, c: &Class) {
    let Class {
        name,
        kind,
        race,
        scene,
        mounts,
        sections,
        core_hp,
        phys,
        centre,
        radius,
        hull_bound,
        engage,
        sight,
        repair_fx,
        cloakable,
        dark_matter,
        points,
        crew_posts,
        length,
        bow,
        collision_bounds,
        mass_centre,
        lifeboats,
        is_lifeboat,
        sphere,
        render_radius,
        tow_points,
        homing_point,
        crew,
        boarding_points,
        // Looks: the model, its effects, sounds and decoration. `skirmish` is a menu flag (the lobby setup digest covers the fleets).
        skirmish: _,
        glb: _,
        flag: _,
        engines: _,
        wake: _,
        explosion_fx: _,
        engine_snd: _,
        ring: _,
        cloak_points: _,
        display_name: _,
        icon: _,
        crew_nodes: _,
        lamps: _,
        // The camera distance at which the ship's own sails turn solid (`sail_fade`).
        pick_distance: _,
    } = c;
    h.s(name);
    // What a map object of the class is: armed or not, whose.
    h.u(kind.kind as u64);
    h.b(kind.takes_owner);
    h.b(kind.armed);
    h.s(race);
    // The scene keys the break-apart clip, whose length decides when a destroyed ship is removed.
    h.opt(scene, |h, s| h.s(s));
    h.list(mounts, mount);
    h.list(sections, section);
    h.f(*core_hp);
    physics(h, phys);
    h.v3(*centre);
    h.f(*radius);
    h.f(*hull_bound);
    h.f(*engage);
    h.f(*sight);
    // The repair effect's name picks the repair time class.
    h.opt(repair_fx, |h, s| h.s(s));
    h.b(*cloakable);
    // A Dark Matter hull is never slowed by a nebula.
    h.b(*dark_matter);
    h.u(u64::from(*points));
    h.u(u64::from(*crew_posts));
    h.f(*length);
    h.f(*bow);
    collision_bounds.iter().for_each(|v| h.v3(*v));
    h.v3(*mass_centre);
    h.u(u64::from(*lifeboats));
    h.b(*is_lifeboat);
    h.v3(sphere.0);
    h.f(sphere.1);
    // The meteor hit chance (`nebula::weather`).
    h.f(*render_radius);
    tow_points.iter().for_each(|v| h.v3(*v));
    h.v3(*homing_point);
    crew.iter().for_each(|n| h.u(u64::from(*n)));
    // Boarding range is measured to these points (`boarding::grapple::in_range`).
    h.list(boarding_points, |h, v| h.v3(*v));
}

fn mount(h: &mut H, m: &Mount) {
    let Mount { pos, rot, arc, gun, bank, parent } = m;
    h.v3(*pos);
    h.q(*rot);
    h.f(*arc);
    h.s(gun);
    h.u(*bank as u64);
    h.opt(parent, |h, p| h.u(*p as u64));
}

fn section(h: &mut H, s: &Section) {
    let Section {
        label,
        layer,
        material,
        hp,
        core_pct,
        min,
        max,
        vital,
        speed,
        turn,
        mission,
        swappable,
        tris,
        destruct,
        adjacent,
        criticals,
        // Looks: the piece that breaks off is drawn only.
        debris: _,
        debris_fx: _,
    } = s;
    h.s(label);
    h.s(layer);
    h.s(material);
    h.f(*hp);
    h.f(*core_pct);
    h.v3(*min);
    h.v3(*max);
    [*vital, *speed, *turn, *mission, *swappable].into_iter().for_each(|b| h.b(b));
    h.list(tris, |h, t| t.iter().for_each(|v| h.v3(*v)));
    h.opt(destruct, |h, d| {
        // Looks: the burst's effect and where it plays. The timings only pace the hidden sections and their bursts since #964 (the
        // removal follows the clip); they stay in the digest as before. PROVISIONAL.
        let Destruct { start, end, fx: _, point: _ } = d;
        h.f(*start);
        h.f(*end);
    });
    h.list(adjacent, |h, i| h.u(*i as u64));
    h.list(criticals, |h, c| h.s(c));
}

fn physics(h: &mut H, p: &Physics) {
    let Physics { mass, thrust, max_speed, rot_friction, max_ang_acc } = p;
    [*mass, *thrust, *max_speed, *rot_friction, *max_ang_acc].into_iter().for_each(|x| h.f(x));
}

fn gun(h: &mut H, g: &GunDef) {
    let GunDef {
        mount_type,
        points,
        exclusion,
        point_defense,
        torpedo_launcher,
        muzzle,
        reload,
        burst,
        burst_reload,
        dev_per_shot,
        range,
        ricochet,
        deviation,
        gravity,
        bullet,
        secondary,
        bullet_torpedo,
        bullet_mine,
        indirect,
        grapple,
        base,
        barrel,
        pivot,
        muzzles,
        yaw_speed,
        pitch_speed,
        pitch_limits,
        lob,
        cloak_fire,
        beam,
        // Looks: the flash and the sound of a shot, the HUD's icon, name and lob cursor and marker.
        muzzle_fx: _,
        sound: _,
        icon: _,
        display_name: _,
        lob_cursor: _,
        lob_marker: _,
    } = g;
    h.opt(mount_type, |h, s| h.s(s));
    h.opt(points, |h, p| h.u(u64::from(*p)));
    h.opt(exclusion, |h, s| h.s(s));
    [*point_defense, *torpedo_launcher, *dev_per_shot, *gravity, *bullet_torpedo, *bullet_mine, *indirect, *grapple, *cloak_fire].into_iter().for_each(|b| h.b(b));
    h.f(*muzzle);
    h.f(*reload);
    h.u(u64::from(*burst));
    h.f(*burst_reload);
    range.iter().chain(ricochet).chain(deviation).chain(pitch_limits).for_each(|x| h.f(*x));
    h.s(bullet);
    h.opt(secondary, |h, s| h.s(s));
    // PROVISIONAL: the turret's parts count, as the shot leaves from their poses.
    h.opt(base, |h, s| h.s(s));
    h.opt(barrel, |h, s| h.s(s));
    h.v3(*pivot);
    h.list(muzzles, |h, v| h.v3(*v));
    h.f(*yaw_speed);
    h.f(*pitch_speed);
    h.opt(lob, |h, x| h.f(*x));
    h.opt(beam, |h, b| {
        // Looks: the beam's width and colour.
        let BeamDef { charge, duration, tick, ramp, max_power, width: _, color: _ } = b;
        [*charge, *duration, *tick, *ramp, *max_power].into_iter().for_each(|x| h.f(x));
    });
}

fn bullet(h: &mut H, b: &BulletDef) {
    let BulletDef {
        physics: phys,
        lifetime,
        hitpoints,
        damage,
        payload,
        net,
        torpedo,
        mine,
        cluster,
        detonate,
        // Looks: the default lob art of a gun that fires it.
        lob_art: _,
        // Looks: the model, effects, sounds and scars.
        glb: _,
        impact_snd: _,
        impact_vol: _,
        impact_max: _,
        hit_fx: _,
        bullet_fx: _,
        travel_snd: _,
        ricochet_snd: _,
        decal: _,
    } = b;
    h.opt(phys, physics);
    h.f(*lifetime);
    h.f(*hitpoints);
    h.map(damage, |h, d| d.iter().for_each(|x| h.f(*x)));
    match *payload {
        Payload::Shell => h.u(0),
        Payload::Blast { radius, duration } => {
            h.u(1);
            [radius, duration].into_iter().for_each(|x| h.f(x));
        }
        Payload::Nova => h.u(2),
        Payload::Grav { radius, duration, magnitude } => {
            h.u(3);
            [radius, duration, magnitude].into_iter().for_each(|x| h.f(x));
        }
        Payload::Mine { sight, speed } => {
            h.u(4);
            [sight, speed].into_iter().for_each(|x| h.f(x));
        }
    }
    h.opt(net, |h, (d, x)| [*d, *x].into_iter().for_each(|v| h.f(v)));
    h.b(*torpedo);
    h.b(*mine);
    h.list(cluster, separation);
    h.b(*detonate);
}

/// A cluster separation: what it spawns, when and how they fly. Its effect and sound are looks.
fn separation(h: &mut H, c: &crate::data::Separation) {
    use crate::data::{ClusterAim, Separation, SplitAt, Spread};
    let Separation { bullet, count, angle, shape, offset, at, keep_parent, effect: _, sound: _, aim, manual } = c;
    h.s(bullet);
    h.u(u64::from(*count));
    h.f(*angle);
    h.u(match shape {
        Spread::Square => 0,
        Spread::Fan => 1,
        Spread::Ring => 2,
    });
    h.f(*offset);
    match *at {
        SplitAt::Apex => h.u(0),
        SplitAt::Time(t) => {
            h.u(1);
            h.f(t);
        }
        SplitAt::Distance(d) => {
            h.u(2);
            h.f(d);
        }
    }
    h.b(*keep_parent);
    h.u(match aim {
        ClusterAim::Path => 0,
        ClusterAim::Down => 1,
        ClusterAim::Target => 2,
        ClusterAim::Lob => 3,
    });
    h.b(*manual);
}

#[cfg(test)]
mod tests;
