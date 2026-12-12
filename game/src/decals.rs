//! Damage decals (scars): a shell that strikes a ship, island or base leaves a scar texture from `BD_DecalTextures`
//! (assets/decals, data/decals.json from tools/export_decals.py): the bucket for the struck section's material, the size class of
//! the bullet's 'Decal Damage Size' (docs/re/gunnery.md, #964). Decoded: every hit that is not a ricochet leaves a scar of
//! 0.25 / 0.5 / 1.0 units unless the owner is fully invulnerable or dying, crowded scars merge (`merge`), no new one once the owner
//! holds more than 150, the texture is one draw from the effect stream, and the rules' damage action scatters 20 f to 40 f scars on
//! each section (`Scatter`). Scars never age: a swappable section's go when it is destroyed (its mesh is swapped for the broken one;
//! a killed hull's when its break-up takes every section down), a section's go when it is repaired back to full, and all go with
//! the owner. PROVISIONAL: the original clips the scar onto the struck triangles; here it is a camera-lit quad facing back along the
//! shell's path.
use bevy::prelude::*;
use std::collections::HashMap;

use crate::combat::{Health, Library};
use crate::data::Class;

/// No new scar once an owner carries more than this many (decoded; per owner, not per section; old ones are never replaced).
const CAP: usize = 150;
/// Scar edge per size class (world units, decoded: the decal box edge).
const SIZE: [f32; 3] = [0.25, 0.5, 1.0];
/// How much of a new scar's class (row) an older one (column) may be covered by, in percent of overlap, before the older one is merged
/// away; at or above it the new scar is refused. An older scar of a smaller class is always merged away.
const KEEP_BELOW: [[f32; 3]; 3] = [[50.0, 20.0, 0.0], [75.0, 10.0, 0.0], [99.0, 70.0, 0.0]];

/// The scars that crowd a new scar of class `new` at `at` among `old` (position, class), or None when one of them refuses it.
/// Returns the indices to merge away and the class the new scar ends up with: two nearby small hits grow into a medium.
fn merge(old: &[(Vec3, u8)], at: Vec3, new: u8) -> Option<(Vec<usize>, u8)> {
    let mut gone = vec![];
    for (i, &(p, class)) in old.iter().enumerate() {
        let r = SIZE[class as usize] + SIZE[new as usize];
        let d = p.distance(at);
        if d >= r {
            continue;
        }
        let overlap = (r * r - d * d) / (r * r) * 100.0;
        if class < new || overlap < KEEP_BELOW[new as usize][class as usize] {
            gone.push(i);
        } else {
            return None;
        }
    }
    let largest = gone.iter().map(|&i| old[i].1).max();
    let class = largest.map_or(new, |l| if new <= l { (l + 1).min(2) } else { new });
    Some((gone, class))
}

/// Section `section` of `owner` (a ship, island or base) was struck at `local` (owner frame) by a shell travelling along `dir` (owner
/// frame). `material` is the damage-table material (`combat::material_key`), which names the art bucket.
#[derive(Message)]
pub struct Scar {
    pub owner: Entity,
    pub section: usize,
    pub local: Vec3,
    pub dir: Vec3,
    pub material: &'static str,
    pub size: u8,
    /// Scattered by the damage action (`Scatter`), not left by a shell.
    pub scattered: bool,
}

/// The rules' 'Damage Group/Unit by X percent' took `fraction` of every section of `owner` (#964): each section with a mesh gets
/// 20 x f to 40 x f scars (rounded up, the count drawn uniformly), each of a random size at a random triangle of the section.
#[derive(Message)]
pub struct Scatter {
    pub owner: Entity,
    pub fraction: f32,
}

#[derive(Resource, Default)]
struct DecalLib {
    /// (material, size class) -> texture names.
    pool: HashMap<(String, u8), Vec<String>>,
    mats: HashMap<String, Handle<StandardMaterial>>,
    quad: Option<Handle<Mesh>>,
}

/// An owner's scars, each with the section it is on, and each section's hit points as `mend` last saw them.
#[derive(Component, Default)]
struct Scars {
    list: Vec<(Entity, usize, Vec3, u8)>,
    last: Vec<f32>,
}

pub fn plugin(app: &mut App) {
    let doc = crate::data::try_json(&crate::assets_dir().join("data/decals.json")).unwrap_or_default();
    let mut pool: HashMap<(String, u8), Vec<String>> = HashMap::new();
    for (name, d) in doc.as_object().into_iter().flatten() {
        let size = d["size"].as_u64().unwrap_or(1) as u8;
        for m in d["materials"].as_array().into_iter().flatten().filter_map(|m| m.as_str()) {
            pool.entry((m.to_string(), size)).or_default().push(name.clone());
        }
    }
    for v in pool.values_mut() {
        v.sort();
    }
    app.add_message::<Scar>()
        .add_message::<Scatter>()
        .insert_resource(DecalLib { pool, ..default() })
        .add_systems(Update, (scatter, place, mend).chain().run_if(in_state(crate::menu::Screen::Battle)));
}

/// A uniform whole number in `lo..=hi` from a draw `r` in [0, 1).
fn pick(r: f32, lo: usize, hi: usize) -> usize {
    (lo + (r * (hi - lo + 1) as f32) as usize).min(hi)
}

/// The scars the damage action scatters over `class` for `fraction` (`Scatter`) on the sections that still stand (`hp`), drawing from
/// `draw`. PROVISIONAL: a section at 0 takes nothing from the action and gets none (a swappable one already shows its broken mesh);
/// the size is drawn uniformly; the scar sits at the picked triangle's centre, facing out along its normal, the side away from the
/// section's box centre (where in the triangle, the size distribution and the facing are not read).
fn scatter_scars(class: &Class, hp: &[f32], owner: Entity, fraction: f32, mut draw: impl FnMut() -> f32) -> Vec<Scar> {
    let (lo, hi) = ((20.0 * fraction).ceil().max(0.0) as usize, (40.0 * fraction).ceil().max(0.0) as usize);
    let mut out = vec![];
    for (section, sec) in class.sections.iter().enumerate().filter(|(j, s)| !s.tris.is_empty() && hp.get(*j).is_some_and(|h| *h > 0.0)) {
        let centre = (sec.min + sec.max) / 2.0;
        for _ in 0..pick(draw(), lo, hi) {
            let size = pick(draw(), 0, 2) as u8;
            let [a, b, c] = sec.tris[pick(draw(), 0, sec.tris.len() - 1)];
            let at = (a + b + c) / 3.0;
            let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
            let out_normal = if normal.dot(at - centre) < 0.0 { -normal } else { normal };
            let material = crate::combat::material_key(&sec.material);
            out.push(Scar { owner, section, local: at, dir: -out_normal, material, size, scattered: true });
        }
    }
    out
}

fn scatter(
    lib: Res<Library>,
    mut rng: ResMut<crate::fx::FxRng>,
    mut msgs: MessageReader<Scatter>,
    mut scars: MessageWriter<Scar>,
    owners: Query<(&Health, Option<&crate::Ship>, Option<&crate::combat::ArmedBase>)>,
) {
    for s in msgs.read() {
        let Ok((hp, ship, base)) = owners.get(s.owner) else { continue };
        let Some(class) = crate::combat::body_class(&lib, ship, base, None) else { continue };
        scars.write_batch(scatter_scars(class, &hp.sections, s.owner, s.fraction, || rng.f()));
    }
}

fn place(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut rng: ResMut<crate::fx::FxRng>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lib: ResMut<DecalLib>,
    mut msgs: MessageReader<Scar>,
    mut owners: Query<(Option<&mut Scars>, &Health)>,
) {
    let lib = &mut *lib;
    // Scars made this frame on an owner that had none yet (its `Scars` is inserted by a command).
    let mut fresh: HashMap<Entity, Scars> = HashMap::new();
    for s in msgs.read() {
        let Ok((scars, hp)) = owners.get_mut(s.owner) else { continue };
        let list = match scars {
            Some(l) => &mut l.into_inner().list,
            // `mend` starts from the hit points as they are now, so only later changes clear.
            None => &mut fresh.entry(s.owner).or_insert_with(|| Scars { list: vec![], last: hp.sections.clone() }).list,
        };
        if list.len() > CAP {
            continue;
        }
        let old: Vec<(Vec3, u8)> = list.iter().map(|o| (o.2, o.3)).collect();
        let Some((gone, class)) = merge(&old, s.local, s.size.min(2)) else { continue };
        // Nearest size class that has art for the material (every retail surface has all three).
        let Some((size, names)) = (class..=2).find_map(|z| lib.pool.get(&(s.material.to_string(), z)).filter(|v| !v.is_empty()).map(|v| (z, v))) else { continue };
        let name = names[pick(rng.f(), 0, names.len() - 1)].clone();
        let quad = lib.quad.get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0))).clone();
        let mat = lib
            .mats
            .entry(name.clone())
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color_texture: Some(assets.load(format!("decals/{name}.png"))),
                    alpha_mode: AlphaMode::Blend,
                    double_sided: true,
                    cull_mode: None,
                    depth_bias: 50.0,
                    perceptual_roughness: 1.0,
                    ..default()
                })
            })
            .clone();
        let facing = -s.dir.normalize_or(Vec3::Z);
        let tf = Transform::from_translation(s.local + facing * 0.05)
            .looking_to(-facing, if facing.y.abs() > 0.9 { Vec3::X } else { Vec3::Y })
            .with_scale(Vec3::splat(SIZE[size as usize]));
        let e = commands.spawn((Mesh3d(quad), MeshMaterial3d(mat), tf, ChildOf(s.owner))).id();
        for &i in gone.iter().rev() {
            commands.entity(list.remove(i).0).try_despawn();
        }
        list.push((e, s.section, s.local, size));
    }
    for (owner, scars) in fresh {
        commands.entity(owner).insert(scars);
    }
}

/// Which of a section's scars go (#964), from its hit points `was` (as last seen) and `now`, its maximum `max` and whether it swaps
/// its mesh when destroyed: a swappable section's when it is destroyed, any section's when it comes back to full (a dock refit or a
/// script heal sets every section whole; passive repair one at a time). A section that does not swap keeps its scars when destroyed.
fn clears(was: f32, now: f32, max: f32, swappable: bool) -> bool {
    (swappable && was > 0.0 && now <= 0.0) || (now >= max && was < max)
}

/// Drops the scars `clears` names. A killed hull's sections all go down when its break-up starts (`Sinking::drive_health`), so its
/// swappable sections lose theirs then; the rest go with the owner.
fn mend(
    mut commands: Commands,
    lib: Res<Library>,
    mut owners: Query<(&Health, &mut Scars, Option<&crate::Ship>, Option<&crate::combat::ArmedBase>, Option<&crate::combat::Sinking>)>,
) {
    for (h, mut scars, ship, base, sinking) in &mut owners {
        let Some(class) = crate::combat::body_class(&lib, ship, base, None) else { continue };
        let now = sinking.and_then(|s| s.drive_health(h)).map_or_else(|| h.sections.clone(), |d| d.sections);
        let Scars { list, last } = &mut *scars;
        let gone: Vec<usize> = (0..now.len().min(class.sections.len()))
            .filter(|&j| clears(last.get(j).copied().unwrap_or(class.sections[j].hp), now[j], class.sections[j].hp, class.sections[j].swappable))
            .collect();
        list.retain(|&(e, section, ..)| {
            let keep = !gone.contains(&section);
            if !keep {
                commands.entity(e).try_despawn();
            }
            keep
        });
        *last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crowded_small_scars_merge_into_a_medium_and_big_ones_refuse_small_ones() {
        let at = Vec3::ZERO;
        // A small scar half covered by a new small one (36 % overlap) is merged away and the new one grows to Medium.
        assert_eq!(merge(&[(Vec3::new(0.4, 0.0, 0.0), 0)], at, 0), Some((vec![0], 1)));
        // Right under it (96 %) the new one is refused.
        assert_eq!(merge(&[(Vec3::new(0.1, 0.0, 0.0), 0)], at, 0), None);
        // Far apart: nothing happens.
        assert_eq!(merge(&[(Vec3::new(5.0, 0.0, 0.0), 0)], at, 0), Some((vec![], 0)));
        // A Large scar under a new Small one refuses it.
        assert_eq!(merge(&[(Vec3::new(0.1, 0.0, 0.0), 2)], at, 0), None);
        // A smaller old scar is always merged away by a bigger new one.
        assert_eq!(merge(&[(Vec3::new(0.1, 0.0, 0.0), 0)], at, 2), Some((vec![0], 2)));
    }

    fn section(hp: f32, swappable: bool) -> crate::data::Section {
        let tri = [Vec3::ZERO, Vec3::X, Vec3::Z];
        let (min, max) = (Vec3::new(0.0, -2.0, 0.0), Vec3::new(1.0, 0.0, 1.0));
        crate::data::Section { hp, swappable, material: "Hull Wood".into(), tris: vec![tri, tri], min, max, ..Default::default() }
    }

    /// An app with `mend`, one ship of a class with a swappable and a fixed section (100 hp each), and its scars: one on each section.
    fn mend_app() -> (App, Entity, [Entity; 2]) {
        let mut class = crate::fixed_tests::synthetic_class();
        class.sections = vec![section(100.0, true), section(100.0, false)];
        let lib = Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, mend).insert_resource(lib);
        let (a, b) = (app.world_mut().spawn_empty().id(), app.world_mut().spawn_empty().id());
        let health = Health { sections: vec![50.0, 50.0], core: 100.0, destroyed: false, struck: false };
        let scars = Scars { list: vec![(a, 0, Vec3::ZERO, 0), (b, 1, Vec3::ZERO, 0)], last: vec![100.0, 100.0] };
        let e = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Enemy), health, scars)).id();
        app.update();
        (app, e, [a, b])
    }

    #[test]
    fn a_destroyed_swappable_section_loses_its_scars_and_a_fixed_one_keeps_them() {
        let (mut app, e, [a, b]) = mend_app();
        assert!(app.world().get_entity(a).is_ok() && app.world().get_entity(b).is_ok(), "scars on damaged sections stay");
        app.world_mut().get_mut::<Health>(e).unwrap().sections = vec![0.0, 0.0];
        app.update();
        assert!(app.world().get_entity(a).is_err(), "the swappable section's scar goes with its mesh");
        assert!(app.world().get_entity(b).is_ok(), "a section that does not swap keeps its scar");
    }

    #[test]
    fn repairing_one_section_whole_removes_only_its_scars() {
        let (mut app, e, [a, b]) = mend_app();
        app.world_mut().get_mut::<Health>(e).unwrap().sections = vec![100.0, 60.0];
        app.update();
        assert!(app.world().get_entity(a).is_err(), "back to full: its scars go");
        assert!(app.world().get_entity(b).is_ok(), "the other section is not full yet");
        // A destroyed fixed section healed whole (a dock refit or script heal) loses its scars too.
        app.world_mut().get_mut::<Health>(e).unwrap().sections = vec![100.0, 0.0];
        app.update();
        assert!(app.world().get_entity(b).is_ok());
        app.world_mut().get_mut::<Health>(e).unwrap().sections = vec![100.0, 100.0];
        app.update();
        assert!(app.world().get_entity(b).is_err());
    }

    #[test]
    fn a_dying_hull_keeps_no_scars_on_its_swappable_sections_once_its_break_up_starts() {
        let (mut app, e, [a, b]) = mend_app();
        app.world_mut().get_mut::<Health>(e).unwrap().destroyed = true;
        app.world_mut().entity_mut(e).insert(crate::combat::Sinking::new());
        app.update();
        assert!(app.world().get_entity(a).is_ok(), "before the 0.14 s step the sections stand");
        app.world_mut().get_mut::<crate::combat::Sinking>(e).unwrap().advance(0.2);
        app.update();
        assert!(app.world().get_entity(a).is_err(), "all sections down: the swappable one's scars go");
        assert!(app.world().get_entity(b).is_ok(), "the fixed one's stay until the hull is removed");
    }

    #[test]
    fn an_owner_holding_150_scars_takes_one_more_and_none_after() {
        let mut app = App::new();
        let mut class = crate::fixed_tests::synthetic_class();
        class.sections = vec![section(100.0, false)];
        let lib = Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() };
        let mut pool = HashMap::new();
        pool.insert(("Wood".to_string(), 0u8), vec!["a".to_string()]);
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<Image>()
            .add_message::<Scar>()
            .insert_resource(lib)
            .insert_resource(crate::fx::FxRng(1))
            .insert_resource(DecalLib { pool, ..default() })
            .add_systems(Update, place);
        let health = Health { sections: vec![100.0], core: 100.0, destroyed: false, struck: false };
        let e = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Enemy), Transform::default(), health)).id();
        // 150 scars far apart from each other and from the new ones.
        let list = (0..150).map(|i| (Entity::PLACEHOLDER, 0, Vec3::new(i as f32 * 10.0, 0.0, 0.0), 0)).collect();
        app.world_mut().entity_mut(e).insert(Scars { list, last: vec![100.0] });
        let hit = |app: &mut App, z: f32| {
            app.world_mut().write_message(Scar { owner: e, section: 0, local: Vec3::new(0.0, 0.0, z), dir: Vec3::Z, material: "Wood", size: 0, scattered: false });
            app.update();
            app.world().get::<Scars>(e).unwrap().list.len()
        };
        assert_eq!(hit(&mut app, 50.0), 151, "at 150 a hit still scars");
        assert_eq!(hit(&mut app, 60.0), 151, "at 151 a hit leaves none");
    }

    #[test]
    fn the_damage_action_scatters_20f_to_40f_scars_per_section() {
        let mut class = crate::fixed_tests::synthetic_class();
        class.sections = vec![section(100.0, true), section(100.0, false), crate::data::Section { tris: vec![], ..section(100.0, false) }];
        let mut x = 99u64;
        let mut draw = || crate::combat::xorshift_unit(&mut x);
        for f in [0.05, 0.3, 1.0] {
            let scars = scatter_scars(&class, &[100.0, 0.0, 100.0], Entity::PLACEHOLDER, f, &mut draw);
            let per = |j| scars.iter().filter(|s| s.section == j).count();
            let (lo, hi) = ((20.0 * f).ceil() as usize, (40.0 * f).ceil() as usize);
            assert!((lo..=hi).contains(&per(0)), "fraction {f}: {} scars, not in {lo}..={hi}", per(0));
            assert_eq!(per(1), 0, "a section at 0 gets none");
            assert_eq!(per(2), 0, "a section with no mesh gets none");
            assert!(scars.iter().all(|s| s.size <= 2 && s.material == "Wood" && s.scattered));
            // The triangle's winding faces down, the section's box lies below it: the scar faces up, out of the section.
            assert!(scars.iter().all(|s| s.dir.y < -0.99), "{:?}", scars[0].dir);
        }
        assert_eq!(pick(0.0, 6, 12), 6);
        assert_eq!(pick(0.9999, 6, 12), 12);
    }
}
