//! One-sided, solid sails (#704). The sail art is two layers: every cloth triangle has a twin at the same place wound the other way, and
//! on the Procyon and pirate sails the two carry different art (the emblem on one side, plain cloth on the other). Imported
//! double-sided (`tools/mdb_to_glb.py` marks every material so), both layers draw from both sides at the same depth, and which one
//! shows changes with the draw order: the emblem comes and goes and the cloth shows as a patchwork of triangles. Every mesh of a cloth
//! section gets a one-sided copy of its material (back faces culled), so each side shows its own layer. The cloth sections are the
//! ones the damage swap finds by node name (`combat::is_cloth_node`: a section whose material is cloth), not a texture-name test.
//! The shared copy is also the sails' solid state (alpha-tested, so overlapping sails sort by depth): the importer leaves the sails
//! see-through (`tools/mdb_to_glb.py`), and only the ship the camera follows fades them (`sail_fade`, through `cloak::fade`).
//! PROVISIONAL: that retail culls the sails' back faces is read from the art (why else author a back layer), not decoded; a few edge
//! triangles have no twin and show from their front only.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::render::render_resource::Face;

use crate::Ship;
use crate::combat::Library;

/// A mesh of a ship's cloth section (added by `one_sided_sails`).
#[derive(Component)]
pub struct Sail;

pub fn plugin(app: &mut App) {
    app.add_systems(PostUpdate, one_sided_sails);
}

/// A copy of an imported sail material in its solid form: front faces only, and alpha-tested rather than blended.
fn solid_front_only(mut sail: StandardMaterial) -> StandardMaterial {
    sail.double_sided = false;
    sail.cull_mode = Some(Face::Back);
    sail.alpha_mode = AlphaMode::Mask(0.5);
    sail.base_color.set_alpha(1.0);
    sail
}

/// New meshes of a ship's cloth sections move onto the one-sided copy of their material (one copy per imported material, shared).
pub(crate) fn one_sided_sails(
    mut commands: Commands,
    lib: Option<Res<Library>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut copies: Local<HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>>,
    mut new: Query<(Entity, &mut MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    ships: Query<&Ship>,
) {
    let Some(lib) = lib else { return };
    for (e, mut mat) in &mut new {
        // The section's node is the mesh itself or an ancestor; the ship is the nearest ancestor that is one.
        let Some(ship) = parents.iter_ancestors(e).find_map(|a| ships.get(a).ok()) else { continue };
        let Some(class) = lib.classes.get(ship.class) else { continue };
        let node = std::iter::once(e).chain(parents.iter_ancestors(e).take_while(|a| !ships.contains(*a)));
        if !node.filter_map(|n| names.get(n).ok()).any(|n| crate::combat::is_cloth_node(class, n.as_str())) {
            continue;
        }
        commands.entity(e).try_insert(Sail);
        let id = mat.0.id();
        let copy = match copies.get(&id) {
            Some(copy) => copy.clone(),
            None => {
                let Some(copy) = materials.get(&mat.0).cloned().map(solid_front_only) else { continue };
                let copy = materials.add(copy);
                copies.insert(id, copy.clone());
                copy
            }
        };
        mat.0 = copy;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Class, Section};

    #[test]
    fn the_meshes_of_cloth_sections_get_one_sided_materials_and_nothing_else_does() {
        let section = |layer: &str, material: &str| Section { layer: layer.into(), material: material.into(), ..default() };
        let class = Class {
            sections: vec![section("Ship_Layer1", "Hull Wood"), section("Ship_Layer2", "Sail Cloth"), section("Ship_Layer3", "Sail Cloth")],
            ..crate::fixed_tests::synthetic_class()
        };
        let lib = Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() };
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<StandardMaterial>().insert_resource(lib).add_systems(Update, one_sided_sails);
        // as imported: double-sided
        let imported = StandardMaterial { double_sided: true, cull_mode: None, alpha_mode: AlphaMode::Blend, base_color: Color::srgba(1.0, 1.0, 1.0, 0.75), ..default() };
        let mut mats = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let (cloth, hull, emblem) = (mats.add(imported.clone()), mats.add(imported.clone()), mats.add(imported));
        let ship = app.world_mut().spawn(Ship::new(0, crate::Side::Player)).id();
        // a section's node holds its meshes (a node of two primitives) or is the mesh; a damaged variant is the same section
        let node = |app: &mut App, name: &str| app.world_mut().spawn((Name::new(name.to_string()), ChildOf(ship))).id();
        let mesh = |app: &mut App, parent: Entity, m: &Handle<StandardMaterial>| app.world_mut().spawn((MeshMaterial3d(m.clone()), ChildOf(parent))).id();
        let (sail_node, hull_node, damaged_node) = (node(&mut app, "Ship_Layer2"), node(&mut app, "Ship_Layer1"), node(&mut app, "ShipDamage_Layer3"));
        let (a, h, d) = (mesh(&mut app, sail_node, &cloth), mesh(&mut app, hull_node, &hull), mesh(&mut app, damaged_node, &emblem));
        // another mesh of the same section and material
        let loose = app.world_mut().spawn((MeshMaterial3d(cloth.clone()), ChildOf(sail_node))).id();
        app.update();
        let shown = |app: &App, e: Entity| app.world().get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0.clone();
        let (sa, sh, sd) = (shown(&app, a), shown(&app, h), shown(&app, d));
        assert_eq!(sh.id(), hull.id(), "a hull section keeps its material");
        assert!(sa.id() != cloth.id() && sd.id() != emblem.id(), "cloth sections get copies, the damaged variant too");
        let mats = app.world().resource::<Assets<StandardMaterial>>();
        let copy = mats.get(&sa).unwrap();
        assert_eq!((copy.double_sided, copy.cull_mode), (false, Some(Face::Back)), "each layer of the sail art from its own side only");
        assert_eq!((copy.alpha_mode, copy.base_color.alpha()), (AlphaMode::Mask(0.5), 1.0), "solid: only the focused ship's sails fade");
        assert!(app.world().get::<Sail>(a).is_some() && app.world().get::<Sail>(d).is_some() && app.world().get::<Sail>(h).is_none(), "the sail meshes are marked");
        assert_eq!(shown(&app, loose).id(), sa.id(), "one copy per imported material, shared by every mesh using it");
        let original = mats.get(&cloth).unwrap();
        assert_eq!((original.double_sided, original.cull_mode, original.alpha_mode), (true, None, AlphaMode::Blend), "the imported material is unchanged");
    }
}
