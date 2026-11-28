//! Sail opacity by camera distance (#704). The importer gives every sail material a fixed see-through alpha (`tools/mdb_to_glb.py`);
//! in the original a ship's sails are solid at normal viewing distance and turn see-through only when the camera is close to that
//! ship. Each ship gets its own copy of its sail materials (`SailFade`), faded from solid at `SOLID` bounding radii from the camera to
//! `CLOSE_ALPHA` at `CLEAR` radii; solid sails are drawn alpha-tested, so overlapping sails sort by depth and do not draw over
//! the sails in front of them. PROVISIONAL: the two distances are not decoded (the camera's nearest is 1.2 radii, `view::retail_zoom_limits`).
//! A look that gives sails a material of its own (render/sails.rs) takes them out of this: only StandardMaterial sails fade here.
use std::collections::HashMap;

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;

use crate::Ship;
use crate::combat::Library;

/// Camera distance (in the ship's bounding radii) from which its sails are solid (PROVISIONAL).
const SOLID: f32 = 2.5;
/// Camera distance (in bounding radii) at and within which its sails are at `CLOSE_ALPHA` (PROVISIONAL).
const CLEAR: f32 = 1.5;
/// Sail opacity with the camera close to the ship (PROVISIONAL: by eye in play, more see-through than the importer's 0.75).
const CLOSE_ALPHA: f32 = 0.5;

/// A ship's own sail materials: a copy per imported material, and its bounding radius.
#[derive(Component)]
struct SailFade {
    radius: f32,
    copies: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
    /// Solidity last written (see `solidity`), so unchanged frames touch no asset.
    shown: Option<f32>,
}

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, (adopt, fade).chain());
}

/// Solidity for a camera `dist` from a ship of bounding `radius`: 1 at `SOLID` radii and beyond, 0 at `CLEAR` and within.
fn solidity(dist: f32, radius: f32) -> f32 {
    let r = radius.max(1.0);
    ((dist / r - CLEAR) / (SOLID - CLEAR)).clamp(0.0, 1.0)
}

/// A sail material at `solidity`.
fn apply(m: &mut StandardMaterial, solidity: f32) {
    if solidity >= 1.0 {
        m.alpha_mode = AlphaMode::Mask(0.5);
        m.base_color.set_alpha(1.0);
    } else {
        m.alpha_mode = AlphaMode::Blend;
        m.base_color.set_alpha(CLOSE_ALPHA + (1.0 - CLOSE_ALPHA) * solidity);
    }
}

/// A new see-through sail mesh of a ship moves onto that ship's own copy of its material.
fn adopt(
    mut commands: Commands,
    lib: Option<Res<Library>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut new: Query<(Entity, &GltfMaterialName, &mut MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>,
    parents: Query<&ChildOf>,
    mut ships: Query<(&Ship, Option<&mut SailFade>)>,
    mut fresh: Local<HashMap<Entity, SailFade>>,
) {
    for (e, name, mut mat) in &mut new {
        if !name.0.to_lowercase().contains("sail") {
            continue;
        }
        if !materials.get(&mat.0).is_some_and(|m| m.alpha_mode == AlphaMode::Blend) {
            continue;
        }
        let Some(ship) = parents.iter_ancestors(e).find(|a| ships.contains(*a)) else { continue };
        let Ok((sh, existing)) = ships.get_mut(ship) else { continue };
        let radius = lib.as_deref().and_then(|l| l.classes.get(sh.class)).map_or(1.0, |c| c.radius);
        let fade = match existing {
            Some(f) => f.into_inner(),
            None => fresh.entry(ship).or_insert_with(|| SailFade { radius, copies: HashMap::new(), shown: None }),
        };
        let id = mat.0.id();
        let copy = match fade.copies.get(&id) {
            Some(copy) => copy.clone(),
            None => {
                let Some(copy) = materials.get(&mat.0).cloned() else { continue };
                let copy = materials.add(copy);
                fade.copies.insert(id, copy.clone());
                fade.shown = None;
                copy
            }
        };
        mat.0 = copy;
    }
    for (ship, fade) in fresh.drain() {
        commands.entity(ship).try_insert(fade);
    }
}

/// Each ship's sail copies follow the camera's distance to it.
fn fade(
    cam: Option<Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ships: Query<(&Transform, &mut SailFade)>,
) {
    let Some(cam) = cam else { return };
    let eye = cam.translation();
    for (tf, mut f) in &mut ships {
        // whole hundredths: a camera drifting a hair does not rewrite the materials every frame
        let s = (solidity(eye.distance(tf.translation), f.radius) * 100.0).round() / 100.0;
        if f.shown == Some(s) {
            continue;
        }
        f.shown = Some(s);
        for copy in f.copies.values() {
            if let Some(mut m) = materials.get_mut(copy) {
                apply(&mut m, s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sails_are_solid_at_normal_distance_and_see_through_only_up_close() {
        let r = 30.0;
        assert_eq!(solidity(SOLID * r, r), 1.0);
        assert_eq!(solidity(300.0, r), 1.0, "a ship across the battle");
        assert_eq!(solidity(1.2 * r, r), 0.0, "the camera's nearest");
        let half = solidity((SOLID + CLEAR) / 2.0 * r, r);
        assert!((half - 0.5).abs() < 1e-5, "{half}");
        let mut m = StandardMaterial { alpha_mode: AlphaMode::Blend, base_color: Color::srgba(1.0, 1.0, 1.0, 0.75), ..default() };
        apply(&mut m, 1.0);
        assert_eq!((m.alpha_mode, m.base_color.alpha()), (AlphaMode::Mask(0.5), 1.0), "solid sails are depth-sorted");
        apply(&mut m, 0.0);
        assert_eq!((m.alpha_mode, m.base_color.alpha()), (AlphaMode::Blend, 0.5), "up close: half see-through");
        apply(&mut m, 0.5);
        assert_eq!(m.base_color.alpha(), 0.75, "halfway between");
    }

    #[test]
    fn each_ship_fades_its_own_sails_and_other_materials_are_left_alone() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<StandardMaterial>().add_systems(Update, (adopt, fade).chain());
        let mut mats = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let sail = mats.add(StandardMaterial { alpha_mode: AlphaMode::Blend, base_color: Color::srgba(1.0, 1.0, 1.0, 0.75), ..default() });
        let hull = mats.add(StandardMaterial::default());
        app.world_mut().spawn((crate::MainCamera, Camera3d::default(), GlobalTransform::default()));
        let near = app.world_mut().spawn((Ship::new(0, crate::Side::Player), Transform::from_xyz(0.0, 0.0, 1.0))).id();
        let far = app.world_mut().spawn((Ship::new(0, crate::Side::Enemy), Transform::from_xyz(0.0, 0.0, 500.0))).id();
        let mesh = |app: &mut App, name: &str, m: &Handle<StandardMaterial>, ship: Entity| {
            let node = app.world_mut().spawn(ChildOf(ship)).id();
            app.world_mut().spawn((GltfMaterialName(name.into()), MeshMaterial3d(m.clone()), ChildOf(node))).id()
        };
        let (a, b, h) = (mesh(&mut app, "Navy_Sail.tga", &sail, near), mesh(&mut app, "Navy_Sail.tga", &sail, far), mesh(&mut app, "hull.tga", &hull, near));
        app.update();
        app.update(); // the ships' SailFade lands with the first update's commands
        let shown = |app: &App, e: Entity| {
            let id = app.world().entity(e).get::<MeshMaterial3d<StandardMaterial>>().unwrap().0.id();
            let m = app.world().resource::<Assets<StandardMaterial>>().get(id).unwrap();
            (id, m.alpha_mode, m.base_color.alpha())
        };
        let (sa, sb, sh) = (shown(&app, a), shown(&app, b), shown(&app, h));
        assert!(sa.0 != sail.id() && sb.0 != sail.id() && sa.0 != sb.0, "each ship its own copy");
        assert_eq!((sa.1, sa.2), (AlphaMode::Blend, CLOSE_ALPHA), "the camera on top of the ship: see-through");
        assert_eq!((sb.1, sb.2), (AlphaMode::Mask(0.5), 1.0), "far away: solid");
        assert_eq!(sh.0, hull.id(), "not a sail");
        let m = app.world().resource::<Assets<StandardMaterial>>().get(&sail).unwrap();
        assert_eq!((m.alpha_mode, m.base_color.alpha()), (AlphaMode::Blend, 0.75), "the imported material is unchanged");
    }
}
