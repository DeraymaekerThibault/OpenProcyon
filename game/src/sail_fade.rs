//! The fade of the local player's sails (#704). In the original only the ship the camera follows fades, and only when that ship
//! belongs to the local player: if you follow an enemy or an ally, their sails stay solid. Every other ship's sails stay solid: the opacity is clamp(1.25 x d / P, 0.1, 1), solid from 0.99 up, where d is the camera's distance to the centre of
//! the ship's bounding sphere and P the class's "Distance to Start Sphere Picking" (`Class::pick_distance`; a class without one
//! uses 2.5 bounding radii, PROVISIONAL). What fades is every mesh of a cloth section (`sail_sides::Sail`, found through the ship's
//! damage sections, not by texture name). The importer leaves the sails see-through (`tools/mdb_to_glb.py`); `sail_sides` gives the
//! shared sail materials their solid, one-sided form, so a ship that is not in focus is solid with no work done here.
//! This file only decides the number: `SailOpacity` sits on the focused ship while it belongs to the local player and is below one, and `cloak::fade` (the one
//! place that swaps a ship's materials for copies and puts them back) multiplies it with the cloak's factor, as the original does.
//! Our own addition (the original has no such pre-pass): while the sails are see-through a depth-only copy of each sail mesh is drawn first (`DepthCopy`, `sail_depth.wesl`),
//! so the colour draw that follows shows only the cloth nearest the camera. All the copies are drawn before all the sails' colour,
//! and both after every other see-through object (`SAILS_LAST`), so the result does not depend on the order of the meshes. Blended alone, a billowed sail drew its far folds and
//! back faces over its front in mesh order, as dark facets, and overlapping sails showed each other's triangles through the cloth.
//! The maintainer's reading of the original is a single blended draw with depth writes on and no pre-pass, which we have not
//! reproduced: the copies are kept because the reporter saw the facets go away with them.
//! A look that gives sails a material of its own (render/sails.rs) takes them out of this: only StandardMaterial sails fade here.
use std::collections::HashMap;

use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ColorWrites, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

use crate::campaign::MissionShip;
use crate::combat::Library;
use crate::commands::Players;
use crate::data::Class;
use crate::sail_sides::Sail;
use crate::ship::FleetMember;
use crate::view::Orbit;
use crate::{MainCamera, PlayerShip, Ship};

/// The original's factor on the camera's distance in units of the picking distance.
const SCALE: f32 = 1.25;
/// The least opacity the sails reach.
const FLOOR: f32 = 0.1;
/// From this opacity up the sails count as fully solid.
const SOLID: f32 = 0.99;
/// The picking distance of a class that has none, in bounding radii (PROVISIONAL: the old by-eye value, 2.5 radii).
const FALLBACK_RADII: f32 = 2.5;

/// Transparent sort offsets (`depth_bias`: world units added toward the camera) that draw the faded ship's sails after every other
/// see-through object, as the original does: first all of their depth-only copies, then all of their colour. The two are further
/// apart than any ship is long, so whatever the meshes' centres no sail's colour is drawn before another sail's depth. Sorted per
/// mesh centre instead (the copy just before its own sail), a sail whose centre sorted nearer was drawn after a farther one's depth
/// was written and lost the pixels where it lay behind it: from behind the sails, where the meshes' centres are nearly level and
/// swap order as the camera moves, see-through sails showed patches of the sky or hull instead of the cloth behind them.
pub const SAILS_LAST: f32 = 1000.0;
const DEPTH_COPIES: f32 = 500.0;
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
            // `depth_bias` is only the sort key (`DEPTH_COPIES`): the depth written must be the sail's own.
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

/// The opacity of the sails of the ship the camera follows, while it is below one (see the module doc).
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct SailOpacity(pub f32);

/// The depth-only copy of one sail mesh, drawn while the ship's sails are see-through.
#[derive(Component)]
struct DepthCopy;

/// A fading ship's depth-only copies (children of its sail meshes), kept while it wears `SailOpacity`.
#[derive(Component)]
struct DepthCopies(Vec<Entity>);

pub fn plugin(app: &mut App) {
    bevy::asset::embedded_asset!(app, "sail_depth.wesl");
    app.add_plugins(MaterialPlugin::<SailDepthMaterial>::default()).add_systems(PostUpdate, (focus_opacity, depth_copies).chain().after(crate::sail_sides::one_sided_sails));
}

/// The opacity of a ship's sails with the camera `dist` from its sphere's centre and `pick` its picking distance.
pub fn opacity(dist: f32, pick: f32) -> f32 {
    let o = (SCALE * dist / pick.max(1.0)).clamp(FLOOR, 1.0);
    if o >= SOLID { 1.0 } else { o }
}

/// A class's picking distance: its ship data's, else 2.5 bounding radii (PROVISIONAL).
fn pick_distance(class: &Class) -> f32 {
    if class.pick_distance > 0.0 { class.pick_distance } else { FALLBACK_RADII * class.sphere.1.max(1.0) }
}

/// The depth-only material for a sail material: its texture, so the art's empty texels stay empty.
fn depth_material(sail: &StandardMaterial) -> SailDepthMaterial {
    let mut base = sail.clone();
    base.alpha_mode = AlphaMode::Blend;
    base.base_color.set_alpha(1.0);
    base.unlit = true;
    base.depth_bias = DEPTH_COPIES;
    SailDepthMaterial { base, extension: SailDepth {} }
}

/// Whether a ship belongs to the player this machine plays: its mission or fleet owner matches the local player's, or (a world
/// without a players table) it is the `PlayerShip` or a member of the local fleet. Allies and enemies are never ours.
fn locally_owned(member: Option<&FleetMember>, mission: Option<&MissionShip>, ours: bool, players: Option<&Players>, fleets: Option<&crate::ship::Fleets>) -> bool {
    let owner = mission.map(|m| m.owner.clone()).or_else(|| member.map(|m| m.0.clone()));
    if let Some(p) = players.filter(|p| !p.list.is_empty()) {
        return owner.map_or(ours, |o| p.list.get(&p.local).is_some_and(|local| local.owner == o));
    }
    ours || owner.is_some_and(|o| fleets.is_some_and(|f| f.local == o))
}

/// `SailOpacity` goes on the ship the camera follows (the orbit's focus, else the player's ship) only when that ship belongs to the
/// local player, and only while its sails are see-through. An enemy or ally in focus keeps solid sails. Whole hundredths, so a
/// camera drifting a hair does not rewrite the materials every frame.
fn focus_opacity(
    mut commands: Commands,
    lib: Option<Res<Library>>,
    orbit: Option<Res<Orbit>>,
    cam: Option<Single<&GlobalTransform, (With<Camera3d>, With<MainCamera>)>>,
    ships: Query<(Entity, &Ship, &GlobalTransform, Option<&SailOpacity>, Option<&FleetMember>, Option<&MissionShip>, Has<PlayerShip>)>,
    player: Query<Entity, With<PlayerShip>>,
    (players, fleets): (Option<Res<Players>>, Option<Res<crate::ship::Fleets>>),
) {
    let (Some(lib), Some(cam)) = (lib, cam) else { return };
    let focus = orbit.as_deref().and_then(|o| o.focus).filter(|e| ships.contains(*e)).or_else(|| player.iter().next());
    let eye = cam.translation();
    for (e, ship, tf, shown, member, mission, ours) in &ships {
        let want = focus.filter(|f| *f == e && locally_owned(member, mission, ours, players.as_deref(), fleets.as_deref())).and_then(|_| {
            let class = lib.classes.get(ship.class)?;
            let o = (opacity(eye.distance(tf.transform_point(class.sphere.0)), pick_distance(class)) * 100.0).round() / 100.0;
            (o < 1.0).then_some(SailOpacity(o))
        });
        if want.as_ref() != shown {
            match want {
                Some(w) => commands.entity(e).try_insert(w),
                None => commands.entity(e).try_remove::<SailOpacity>(),
            };
        }
    }
}

/// While a ship wears `SailOpacity`, each of its sail meshes has a depth-only child; they go when the sails are solid again.
fn depth_copies(
    mut commands: Commands,
    mut depth_materials: ResMut<Assets<SailDepthMaterial>>,
    materials: Res<Assets<StandardMaterial>>,
    fading: Query<Entity, (With<SailOpacity>, Without<DepthCopies>)>,
    drawn: Query<(Entity, &DepthCopies), Without<SailOpacity>>,
    children: Query<&Children>,
    sails: Query<(&MeshMaterial3d<StandardMaterial>, &Mesh3d), With<Sail>>,
) {
    for ship in &fading {
        let mut by_material: HashMap<AssetId<StandardMaterial>, Handle<SailDepthMaterial>> = HashMap::new();
        let mut made = vec![];
        for d in children.iter_descendants(ship) {
            let Ok((mat, mesh)) = sails.get(d) else { continue };
            let depth = match by_material.get(&mat.0.id()) {
                Some(depth) => depth.clone(),
                None => {
                    let Some(sail) = materials.get(&mat.0) else { continue };
                    let depth = depth_materials.add(depth_material(sail));
                    by_material.insert(mat.0.id(), depth.clone());
                    depth
                }
            };
            let shadows = (NotShadowCaster, NotShadowReceiver);
            made.push(commands.spawn((DepthCopy, mesh.clone(), MeshMaterial3d(depth), Transform::default(), Visibility::Inherited, shadows, ChildOf(d))).id());
        }
        commands.entity(ship).try_insert(DepthCopies(made));
    }
    for (ship, copies) in &drawn {
        for c in &copies.0 {
            commands.entity(*c).try_despawn();
        }
        commands.entity(ship).try_remove::<DepthCopies>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Library;

    #[test]
    fn the_opacity_follows_the_originals_formula() {
        let p = 95.0; // a Frigate's picking distance
        assert_eq!(opacity(0.0, p), FLOOR, "on top of the ship: the floor");
        assert!((opacity(p / 2.0, p) - 0.625).abs() < 1e-5, "1.25 x d / P");
        assert!(opacity(75.0, p) < 1.0 && opacity(76.0, p) == 1.0, "from 0.99 up the sails are solid");
        assert_eq!(opacity(1000.0, p), 1.0);
    }

    #[test]
    fn a_class_without_a_picking_distance_uses_two_and_a_half_radii() {
        let class = |pick| Class { pick_distance: pick, sphere: (Vec3::ZERO, 20.0), ..crate::fixed_tests::synthetic_class() };
        assert_eq!(pick_distance(&class(95.0)), 95.0);
        assert_eq!(pick_distance(&class(0.0)), 50.0);
    }

    fn lib() -> Library {
        let class = Class { pick_distance: 100.0, sphere: (Vec3::new(0.0, 0.0, 10.0), 20.0), ..crate::fixed_tests::synthetic_class() };
        Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() }
    }

    #[test]
    fn a_focused_ship_is_ours_only_when_the_local_player_owns_it() {
        use crate::commands::{Player, PlayerId, Players};
        let navy = FleetMember("Navy".into(), 0);
        let ally = FleetMember("Ally".into(), 0);
        let players = Players {
            list: [
                (PlayerId(0), Player { owner: "Navy".into(), side: crate::Side::Player, human: true }),
                (PlayerId(1), Player { owner: "Ally".into(), side: crate::Side(1), human: false }),
            ]
            .into(),
            local: PlayerId(0),
            ..Default::default()
        };
        assert!(locally_owned(Some(&navy), None, true, Some(&players), None), "our command ship");
        assert!(locally_owned(Some(&navy), None, false, Some(&players), None), "a secondary of our fleet");
        assert!(!locally_owned(Some(&ally), None, false, Some(&players), None), "an ally");
        assert!(!locally_owned(None, None, false, Some(&players), None), "a ship with no owner");
    }

    #[test]
    fn only_the_focused_ship_fades_and_only_it_has_depth_copies() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_asset::<SailDepthMaterial>()
            .insert_resource(lib())
            .insert_resource(Orbit { yaw: 0.0, pitch: 0.0, dist: 100.0, focus: None })
            .add_systems(Update, (focus_opacity, depth_copies).chain());
        let sail = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let cam = app.world_mut().spawn((MainCamera, Camera3d::default(), GlobalTransform::from_xyz(0.0, 0.0, 0.0))).id();
        let ship = |app: &mut App, at: Vec3, player: bool| {
            let e = app.world_mut().spawn((Ship::new(0, crate::Side::Player), GlobalTransform::from_translation(at))).id();
            if player {
                app.world_mut().entity_mut(e).insert(PlayerShip);
            }
            let node = app.world_mut().spawn(ChildOf(e)).id();
            let s = app.world_mut().spawn((Sail, Mesh3d(Handle::default()), MeshMaterial3d(sail.clone()), ChildOf(node))).id();
            (e, s)
        };
        let (mine, my_sail) = ship(&mut app, Vec3::new(0.0, 0.0, 5.0), true);
        let (other, other_sail) = ship(&mut app, Vec3::new(0.0, 0.0, 6.0), false);
        let faded = |app: &App, e: Entity| app.world().get::<SailOpacity>(e).map(|o| o.0);
        let copies = |app: &App, e: Entity| app.world().get::<Children>(e).map_or(0, |c| c.iter().filter(|k| app.world().get::<DepthCopy>(*k).is_some()).count());
        app.update();
        app.update();
        // no focus: the player's ship follows; the sphere's centre is 15 away: 1.25 x 15 / 100
        assert_eq!(faded(&app, mine), Some(0.19), "the camera on the followed ship's sphere");
        assert_eq!(faded(&app, other), None, "another ship keeps solid sails whatever the distance");
        assert_eq!((copies(&app, my_sail), copies(&app, other_sail)), (1, 0), "a see-through sail draws its depth first");
        // the focus moves to the other ship (an ally or enemy): its sails stay solid, and so do ours
        app.world_mut().resource_mut::<Orbit>().focus = Some(other);
        app.update();
        app.update();
        assert_eq!((faded(&app, mine), faded(&app, other)), (None, None), "following a ship that is not ours fades nobody");
        assert_eq!((copies(&app, my_sail), copies(&app, other_sail)), (0, 0), "and no depth copies");
        // the focus returns to the player's ship
        app.world_mut().resource_mut::<Orbit>().focus = Some(mine);
        app.update();
        app.update();
        assert_eq!((faded(&app, mine).is_some(), faded(&app, other)), (true, None), "the fade returns with the focus to our ship");
        assert_eq!((copies(&app, my_sail), copies(&app, other_sail)), (1, 0));
        // far away the sails are solid and there is nothing to draw
        app.world_mut().entity_mut(cam).insert(GlobalTransform::from_xyz(0.0, 0.0, 500.0));
        app.update();
        app.update();
        assert_eq!((faded(&app, mine), copies(&app, my_sail)), (None, 0));
    }
}
