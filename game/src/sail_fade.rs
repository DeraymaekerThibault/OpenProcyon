//! Sail opacity by camera distance (#704). The importer gives every sail material a fixed see-through alpha (`tools/mdb_to_glb.py`);
//! in the original a ship's sails are solid at normal viewing distance and turn see-through only when the camera is close to that
//! ship. Each ship gets its own copy of its sail materials (`SailFade`), faded from solid at `SOLID` bounding radii from the camera to
//! `CLOSE_ALPHA` at `CLEAR` radii; solid sails are drawn alpha-tested, so overlapping sails sort by depth and do not draw over
//! the sails in front of them. PROVISIONAL: the two distances are not decoded (the camera's nearest is 1.2 radii, `view::retail_zoom_limits`).
//! A see-through sail is drawn twice: first a depth-only copy (`SailDepth`), then its colour, which then shows only the cloth nearest
//! the camera. Blended alone, a billowed sail drew its far folds and back faces over its front in mesh order, as dark facets, and
//! overlapping sails showed each other's triangles through the cloth.
//! The sail copies are one-sided (back faces culled). The sail art is two layers: every cloth triangle has a twin at the same place
//! wound the other way, and on the Procyon and pirate sails the two carry different art (the emblem on one side, plain cloth on the
//! other). Imported double-sided (`tools/mdb_to_glb.py` marks every material so), both layers drew from both sides at the same depth,
//! and which one showed changed with the draw order and the fade: the emblem came and went, and the cloth showed as a patchwork of
//! triangles. One-sided, each side shows its own layer. PROVISIONAL: that retail culls the sails' back faces is read from the art
//! (why else author a back layer), not decoded; a few edge triangles have no twin and show from their front only.
//! The emblem sail of Silver's Man-o'-War is not named like a sail and was imported opaque, so it stayed solid when the other
//! sails faded (`is_sail`).
//! A look that gives sails a material of its own (render/sails.rs) takes them out of this: only StandardMaterial sails fade here.
use std::collections::HashMap;

use bevy::gltf::GltfMaterialName;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ColorWrites, Face, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use crate::Ship;
use crate::combat::Library;

/// Camera distance (in the ship's bounding radii) from which its sails are solid (PROVISIONAL).
const SOLID: f32 = 2.5;
/// Camera distance (in bounding radii) at and within which its sails are at `CLOSE_ALPHA` (PROVISIONAL).
const CLEAR: f32 = 1.5;
/// Sail opacity with the camera close to the ship (PROVISIONAL: by eye in play, more see-through than the importer's 0.75).
const CLOSE_ALPHA: f32 = 0.5;

/// Transparent sort key of a sail's depth-only copy: just behind the sail, so it is drawn right before the sail's colour.
const DEPTH_FIRST: f32 = -0.001;
const DEPTH_SHADER: &str = "embedded://openprocyon/sail_depth.wesl";

/// The depth-only draw of a see-through sail: it writes depth and no colour (`sail_depth.wesl`).
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct SailDepth {}
impl MaterialExtension for SailDepth {
    fn fragment_shader() -> ShaderRef {
        DEPTH_SHADER.into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
            // `depth_bias` is only the sort key (`DEPTH_FIRST`): the depth written must be the sail's own.
            depth.bias.constant = 0;
        }
        if let Some(fragment) = descriptor.fragment.as_mut() {
            for target in fragment.targets.iter_mut().flatten() {
                target.write_mask = ColorWrites::empty();
            }
        }
        Ok(())
    }
}
pub type SailDepthMaterial = ExtendedMaterial<StandardMaterial, SailDepth>;

/// The depth-only copy of one sail mesh, drawn while the ship's sails are see-through.
#[derive(Component)]
struct DepthCopy;

/// A ship's own sail materials: a copy per imported material, and its bounding radius.
#[derive(Component)]
struct SailFade {
    radius: f32,
    copies: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
    /// The depth-only material of each copy.
    depths: HashMap<AssetId<StandardMaterial>, Handle<SailDepthMaterial>>,
    /// (sail mesh, its depth-only copy)
    meshes: Vec<(Entity, Entity)>,
    /// Solidity last written (see `solidity`), so unchanged frames touch no asset.
    shown: Option<f32>,
}

pub fn plugin(app: &mut App) {
    bevy::asset::embedded_asset!(app, "sail_depth.wesl");
    app.add_plugins(MaterialPlugin::<SailDepthMaterial>::default()).add_systems(PostUpdate, (adopt, fade).chain());
}

/// The depth-only material for a sail material: its texture, so the art's empty texels stay empty.
fn depth_material(sail: &StandardMaterial) -> SailDepthMaterial {
    let mut base = sail.clone();
    base.alpha_mode = AlphaMode::Blend;
    base.base_color.set_alpha(1.0);
    base.unlit = true;
    base.depth_bias = DEPTH_FIRST;
    SailDepthMaterial { base, extension: SailDepth {} }
}

/// Whether a material is a sail's: the retail sail textures are named "...sail...", but the pirate emblem sail of Silver's
/// Man-o'-War ("js pirate orange.tga": orange zigzag edge, skull and atom) is not, and the importer left it opaque. PROVISIONAL: the
/// one such texture found in the retail ships (a scan of every exported model's materials).
fn is_sail(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("sail") || name.contains("pirate orange")
}

/// A ship's copy of an imported sail material: one-sided, so each layer of the two-layer sail art shows from its own side only.
fn one_sided(mut sail: StandardMaterial) -> StandardMaterial {
    sail.double_sided = false;
    sail.cull_mode = Some(Face::Back);
    sail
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
    mut depth_materials: ResMut<Assets<SailDepthMaterial>>,
    mut new: Query<(Entity, &GltfMaterialName, &mut MeshMaterial3d<StandardMaterial>, Option<&Mesh3d>), Added<MeshMaterial3d<StandardMaterial>>>,
    parents: Query<&ChildOf>,
    mut ships: Query<(&Ship, Option<&mut SailFade>)>,
    mut fresh: Local<HashMap<Entity, SailFade>>,
) {
    for (e, name, mut mat, mesh) in &mut new {
        if !is_sail(&name.0) {
            continue;
        }
        // The importer made the sails see-through; the emblem sail it did not recognise is opaque and joins them here.
        if !materials.get(&mat.0).is_some_and(|m| m.alpha_mode == AlphaMode::Blend || !name.0.to_lowercase().contains("sail")) {
            continue;
        }
        let Some(ship) = parents.iter_ancestors(e).find(|a| ships.contains(*a)) else { continue };
        let Ok((sh, existing)) = ships.get_mut(ship) else { continue };
        let radius = lib.as_deref().and_then(|l| l.classes.get(sh.class)).map_or(1.0, |c| c.radius);
        let fade = match existing {
            Some(f) => f.into_inner(),
            None => fresh.entry(ship).or_insert_with(|| SailFade { radius, copies: HashMap::new(), depths: HashMap::new(), meshes: vec![], shown: None }),
        };
        let id = mat.0.id();
        let copy = match fade.copies.get(&id) {
            Some(copy) => copy.clone(),
            None => {
                let Some(copy) = materials.get(&mat.0).cloned().map(one_sided) else { continue };
                fade.depths.insert(id, depth_materials.add(depth_material(&copy)));
                let copy = materials.add(copy);
                fade.copies.insert(id, copy.clone());
                copy
            }
        };
        fade.shown = None;
        mat.0 = copy;
        if let (Some(mesh), Some(depth)) = (mesh, fade.depths.get(&id)) {
            let shadows = (NotShadowCaster, NotShadowReceiver);
            let copy = commands.spawn((DepthCopy, mesh.clone(), MeshMaterial3d(depth.clone()), Transform::default(), Visibility::Hidden, shadows, ChildOf(e))).id();
            fade.meshes.push((e, copy));
        }
    }
    for (ship, fade) in fresh.drain() {
        commands.entity(ship).try_insert(fade);
    }
}

/// Each ship's sail copies follow the camera's distance to it; the depth-only copies are drawn while the sails are see-through and
/// still wear the ship's sail copy (a cloak swaps in materials of its own and fades the whole ship).
fn fade(
    cam: Option<Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ships: Query<(&Transform, &mut SailFade)>,
    sails: Query<&MeshMaterial3d<StandardMaterial>>,
    mut depths: Query<&mut Visibility, With<DepthCopy>>,
) {
    let Some(cam) = cam else { return };
    let eye = cam.translation();
    for (tf, mut f) in &mut ships {
        // whole hundredths: a camera drifting a hair does not rewrite the materials every frame
        let s = (solidity(eye.distance(tf.translation), f.radius) * 100.0).round() / 100.0;
        for (sail, copy) in &f.meshes {
            let own = sails.get(*sail).is_ok_and(|m| f.copies.values().any(|c| c.id() == m.0.id()));
            if let Ok(mut vis) = depths.get_mut(*copy) {
                vis.set_if_neq(if own && s < 1.0 { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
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
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<StandardMaterial>().init_asset::<SailDepthMaterial>().add_systems(Update, (adopt, fade).chain());
        let mut mats = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        // as imported: double-sided (`tools/mdb_to_glb.py`)
        let imported = StandardMaterial { alpha_mode: AlphaMode::Blend, base_color: Color::srgba(1.0, 1.0, 1.0, 0.75), double_sided: true, cull_mode: None, ..default() };
        let sail = mats.add(imported);
        let hull = mats.add(StandardMaterial::default());
        // Silver's emblem sail: not named like a sail, imported opaque
        let emblem = mats.add(StandardMaterial { double_sided: true, cull_mode: None, ..default() });
        app.world_mut().spawn((crate::MainCamera, Camera3d::default(), GlobalTransform::default()));
        let near = app.world_mut().spawn((Ship::new(0, crate::Side::Player), Transform::from_xyz(0.0, 0.0, 1.0))).id();
        let far = app.world_mut().spawn((Ship::new(0, crate::Side::Enemy), Transform::from_xyz(0.0, 0.0, 500.0))).id();
        let mesh = |app: &mut App, name: &str, m: &Handle<StandardMaterial>, ship: Entity| {
            let node = app.world_mut().spawn(ChildOf(ship)).id();
            app.world_mut().spawn((GltfMaterialName(name.into()), MeshMaterial3d(m.clone()), Mesh3d(Handle::default()), ChildOf(node))).id()
        };
        let (a, b, h) = (mesh(&mut app, "Navy_Sail.tga", &sail, near), mesh(&mut app, "Navy_Sail.tga", &sail, far), mesh(&mut app, "hull.tga", &hull, near));
        let emblem_mesh = mesh(&mut app, "js pirate orange.tga", &emblem, near);
        app.update();
        app.update(); // the ships' SailFade lands with the first update's commands
        let shown = |app: &App, e: Entity| {
            let id = app.world().entity(e).get::<MeshMaterial3d<StandardMaterial>>().unwrap().0.id();
            let m = app.world().resource::<Assets<StandardMaterial>>().get(id).unwrap();
            (id, m.alpha_mode, m.base_color.alpha())
        };
        let (sa, sb, sh) = (shown(&app, a), shown(&app, b), shown(&app, h));
        let e = shown(&app, emblem_mesh);
        assert!(e.0 != emblem.id(), "the emblem sail is a sail too");
        assert_eq!((e.1, e.2), (AlphaMode::Blend, CLOSE_ALPHA), "it fades with the other sails");
        assert!(sa.0 != sail.id() && sb.0 != sail.id() && sa.0 != sb.0, "each ship its own copy");
        assert_eq!((sa.1, sa.2), (AlphaMode::Blend, CLOSE_ALPHA), "the camera on top of the ship: see-through");
        assert_eq!((sb.1, sb.2), (AlphaMode::Mask(0.5), 1.0), "far away: solid");
        assert_eq!(sh.0, hull.id(), "not a sail");
        let copy = app.world().resource::<Assets<StandardMaterial>>().get(sa.0).unwrap();
        assert_eq!((copy.cull_mode, copy.double_sided), (Some(Face::Back), false), "each layer of the sail art from its own side only");
        let depth = |app: &App, e: Entity| {
            let kids = app.world().get::<Children>(e).map(|c| c.to_vec()).unwrap_or_default();
            let copies: Vec<Entity> = kids.into_iter().filter(|k| app.world().get::<DepthCopy>(*k).is_some()).collect();
            assert_eq!(copies.len(), 1, "one depth-only copy per sail mesh");
            *app.world().get::<Visibility>(copies[0]).unwrap()
        };
        assert_eq!(depth(&app, a), Visibility::Inherited, "a see-through sail draws its depth first");
        assert_eq!(depth(&app, b), Visibility::Hidden, "a solid sail needs no depth copy");
        assert!(app.world().get::<Children>(h).is_none(), "not a sail: no copy");
        // a cloak swaps in a material of its own: the copy steps aside
        let cloaked = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        app.world_mut().get_mut::<MeshMaterial3d<StandardMaterial>>(a).unwrap().0 = cloaked;
        app.update();
        assert_eq!(depth(&app, a), Visibility::Hidden);
        let dm = app.world().resource::<Assets<SailDepthMaterial>>().iter().next().unwrap().1;
        assert_eq!((dm.base.alpha_mode, dm.base.depth_bias, dm.base.base_color.alpha()), (AlphaMode::Blend, DEPTH_FIRST, 1.0));
        assert_eq!(dm.base.cull_mode, Some(Face::Back), "the depth copy writes only the side that shows");
        let m = app.world().resource::<Assets<StandardMaterial>>().get(&sail).unwrap();
        assert_eq!((m.alpha_mode, m.base_color.alpha(), m.cull_mode), (AlphaMode::Blend, 0.75, None), "the imported material is unchanged");
    }
}
