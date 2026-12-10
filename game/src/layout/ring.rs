//! Not retail: `world.ring` (docs/hud-layout.md): a mod's picture lying flat under the selected ship in place of the classic compass disc, the
//! objective mark pointing from the command ship at the current objective point, and one pip per radar contact at its bearing.
//! Visibility follows the classic indicator: hidden in cinematics and with `hud off`; the objective mark only with an objective point.
use bevy::prelude::*;

use super::Loaded;
use crate::panels::{Contacts, MAX_CONTACTS};
use crate::{Library, PlayerShip, Ship};

#[derive(Component, Clone, Copy, PartialEq)]
pub(super) enum Part {
    Ring,
    Objective,
    Pip(usize, bool),
}

/// How far under the ship's origin the ring lies, as a share of its radius. PROVISIONAL: the classic compass mesh lies about 4 of
/// its 5.9 model units below the ship.
const DEPTH: f32 = 4.0 / 5.9;

fn flat(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, assets: &AssetServer, image: &str) -> (Mesh3d, MeshMaterial3d<StandardMaterial>) {
    // A unit square in the ground plane; its texture's top edge faces -z (north).
    let mesh = meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5)));
    let material = materials.add(StandardMaterial {
        base_color_texture: (!image.is_empty()).then(|| assets.load(image.to_string())),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    (Mesh3d(mesh), MeshMaterial3d(material))
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn update(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    ships: Query<(Entity, &Transform, &Ship, Has<PlayerShip>), Without<Part>>,
    (fleets, table): (Res<crate::ship::Fleets>, crate::alliance::Viewer),
    mission: Option<Res<crate::campaign::Mission>>,
    skirmish: Option<Res<crate::rules::skirmish::SkirmishScript>>,
    contacts: Res<Contacts>,
    mut parts: Query<(&Part, &mut Transform, &mut Visibility)>,
) {
    let Some(spec) = loaded.0.world.ring.as_ref() else { return };
    if parts.is_empty() {
        commands.spawn((crate::Scenario, Part::Ring, Visibility::Hidden, Transform::default(), flat(&mut meshes, &mut materials, &assets, &spec.image)));
        if let Some(o) = &spec.objective {
            commands.spawn((crate::Scenario, Part::Objective, Visibility::Hidden, Transform::default(), flat(&mut meshes, &mut materials, &assets, &o.image)));
        }
        if let Some(p) = &spec.contacts {
            for (friendly, image) in [(false, &p.enemy), (true, &p.friend)] {
                let look = flat(&mut meshes, &mut materials, &assets, image);
                for i in 0..MAX_CONTACTS {
                    commands.spawn((crate::Scenario, Part::Pip(i, friendly), Visibility::Hidden, Transform::default(), look.clone()));
                }
            }
        }
        return;
    }
    let Some((_, primary, pship, _)) = ships.iter().find(|s| s.3) else {
        for (_, _, mut v) in &mut parts {
            v.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let off = crate::panels::cinematic(mission.as_deref()) || crate::rules::console::hud_hidden();
    let goal = crate::panels::objective_goal(mission.as_deref(), skirmish.as_deref(), &fleets, &table);
    let radius = |ship: &Ship| {
        let c = &lib.classes[ship.class];
        c.radius * c.ring
    };
    // The ring stands under the selected ship (the classic compass does); the objective mark and the pips measure from the command ship.
    let (ring_tf, ring_ship) = fleets.selected.and_then(|e| ships.get(e).ok()).map_or((primary, pship), |s| (s.1, s.2));
    let r = radius(ring_ship) * spec.radius;
    let pr = radius(pship) * spec.radius;
    let below = |tf: &Transform, base: f32| tf.translation - Vec3::Y * base * DEPTH;
    for (part, mut tf, mut vis) in &mut parts {
        let show = !off
            && match part {
                Part::Ring => true,
                Part::Objective => goal.is_some(),
                Part::Pip(i, friendly) => (if *friendly { &contacts.friendly } else { &contacts.hostile }).len() > *i,
            };
        vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        if !show {
            continue;
        }
        match part {
            Part::Ring => {
                tf.translation = below(ring_tf, radius(ring_ship));
                tf.scale = Vec3::splat(2.0 * r);
                tf.rotation = if spec.north { Quat::IDENTITY } else { Quat::from_rotation_y(ring_tf.rotation.to_euler(EulerRot::YXZ).0) };
            }
            Part::Objective => {
                let (Some(o), Some(g)) = (&spec.objective, goal) else { continue };
                let d = Vec3::new(g.x - primary.translation.x, 0.0, g.z - primary.translation.z).normalize_or(Vec3::NEG_Z);
                tf.translation = below(primary, radius(pship)) + d * pr * o.at;
                tf.scale = Vec3::splat(o.size * pr * 2.0);
                // The picture's top (-z) points along `d`.
                tf.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, d);
            }
            Part::Pip(i, friendly) => {
                let (Some(p), Some(v)) = (&spec.contacts, (if *friendly { &contacts.friendly } else { &contacts.hostile }).get(*i)) else { continue };
                // Contacts are in the command ship's frame (x starboard, y forward), as the classic radar disc shows them.
                let w = primary.rotation * Vec3::new(v.x, 0.0, -v.y);
                let d = Vec3::new(w.x, 0.0, w.z).normalize_or(Vec3::NEG_Z);
                tf.translation = below(primary, radius(pship)) + d * pr * p.at;
                tf.scale = Vec3::splat(p.size * pr * 2.0);
                tf.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, d);
            }
        }
    }
}
