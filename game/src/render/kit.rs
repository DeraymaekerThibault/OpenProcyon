//! Not retail: the pieces every render block repeats, in one place. A block that restyles a retail mesh swaps its material
//! (`swap`), draws added light like the retail ONE/ONE effects (`additive`, `additive_base`) or stays behind the world without
//! writing depth (`no_depth_write`). A block that picks a rule by a retail name (effect, bullet, material) matches it with
//! `Names` and `first`, so every block of the profile matches the same way. New blocks use these instead of their own copies.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::EntityCommands;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{BlendComponent, BlendFactor, BlendOperation, BlendState, RenderPipelineDescriptor};
use serde_json::Value;

/// The name fragments a profile rule matches by (`match`, `skip`, ...): one string or a list of them. A name matches when it
/// contains any of the fragments, letter case ignored; no fragments match nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names(Vec<String>);

impl Names {
    /// The fragments of a string or a list of strings, lower-cased; empty ones are dropped.
    pub fn parse(v: &Value) -> Names {
        let list: Vec<&str> = match v {
            Value::String(s) => vec![s],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        Names(list.into_iter().filter(|s| !s.is_empty()).map(str::to_lowercase).collect())
    }

    /// `parse`, or `default` when the key is absent (an empty list given stays empty).
    pub fn parse_or(v: &Value, default: &[&str]) -> Names {
        if v.is_null() { Names(default.iter().map(|s| s.to_lowercase()).collect()) } else { Names::parse(v) }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn matches(&self, name: &str) -> bool {
        self.matches_lower(&name.to_lowercase())
    }

    /// `matches` for a name already in lower case.
    pub fn matches_lower(&self, lower: &str) -> bool {
        self.0.iter().any(|f| lower.contains(f.as_str()))
    }
}

/// The index of the first rule whose `Names` (picked by `names`) match `name`: the profile's "first match wins".
pub fn first<T>(rules: &[T], name: &str, names: impl Fn(&T) -> &Names) -> Option<usize> {
    let lower = name.to_lowercase();
    rules.iter().position(|r| names(r).matches_lower(&lower))
}

/// Retail ONE/ONE: the shader writes unpremultiplied light and it is only ever added; no depth bias of its own.
pub fn additive(descriptor: &mut RenderPipelineDescriptor) {
    let component = BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::One, operation: BlendOperation::Add };
    if let Some(fragment) = descriptor.fragment.as_mut() {
        for target in fragment.targets.iter_mut().flatten() {
            target.blend = Some(BlendState { color: component, alpha: component });
        }
    }
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.bias.constant = 0;
    }
}

/// Depth-tested, never written: something drawn behind or under the world that must not hide what comes after it.
pub fn no_depth_write(descriptor: &mut RenderPipelineDescriptor) {
    if let Some(depth) = descriptor.depth_stencil.as_mut() {
        depth.depth_write_enabled = Some(false);
    }
}

/// Unlit, two-sided, drawn after the scene's blended meshes like the retail additive effects.
pub fn additive_base(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: texture,
        unlit: true,
        cull_mode: None,
        double_sided: true,
        alpha_mode: AlphaMode::Blend,
        depth_bias: crate::fx::ADDITIVE_SORT_BIAS,
        ..default()
    }
}

/// The retail mesh and the profile's mesh, so the compare key can put either on the entity without rebuilding it.
#[derive(Component, Clone)]
pub struct MeshPair {
    pub retail: Handle<Mesh>,
    pub styled: Handle<Mesh>,
}

/// Both materials of a mesh the profile restyled, so the compare key wears one or the other.
#[derive(Component)]
pub struct Swapped<R: Material, S: Material> {
    pub retail: Handle<R>,
    pub styled: Handle<S>,
}

/// Drawn only while the Remaster look is showing. `shown` is the visibility to put back.
#[derive(Component)]
pub struct ProfileOnly {
    pub shown: Visibility,
}

/// Whether the compare key is showing the classic picture. The profile systems read this; it changes only when that key flips.
#[derive(Resource, Default)]
pub struct Showing {
    pub classic: bool,
}

/// Wears the retail or the profile material, matching [`Showing`].
pub fn present_swapped<R: Material, S: Material>(
    showing: Option<Res<Showing>>,
    mut commands: Commands,
    meshes: Query<(Entity, &Swapped<R, S>, Has<MeshMaterial3d<S>>)>,
    mut was: Local<Option<bool>>,
) {
    let Some(showing) = showing else { return };
    if *was == Some(showing.classic) {
        return;
    }
    let first = was.is_none();
    *was = Some(showing.classic);
    if first {
        return;
    }
    for (e, swapped, styled) in &meshes {
        if showing.classic && styled {
            swap::<S, R>(&mut commands, e, swapped.retail.clone());
        } else if !showing.classic && !styled {
            swap::<R, S>(&mut commands, e, swapped.styled.clone());
        }
    }
}

/// Puts material `to` on a mesh in place of its `From` material, keeping the mesh; the entity may be gone by the time the
/// commands apply (short effects), so nothing fails. Returns the entity's commands for whatever the block marks it with.
pub fn swap<'a, From: Material, To: Material>(commands: &'a mut Commands, e: Entity, to: Handle<To>) -> EntityCommands<'a> {
    let mut entity = commands.entity(e);
    entity.try_remove::<MeshMaterial3d<From>>().try_insert(MeshMaterial3d(to));
    entity
}

/// The empty, hidden, never-culled mesh a block refills every frame through a `QuadBatch`; it goes with the battle (`Scenario`).
pub fn spawn_batch_mesh<M: Material>(commands: &mut Commands, meshes: &mut Assets<Mesh>, material: Handle<M>, marker: impl Bundle) {
    commands.spawn((
        crate::Scenario,
        marker,
        ProfileOnly { shown: Visibility::Hidden },
        Mesh3d(meshes.add(crate::fx::placeholder_mesh())),
        MeshMaterial3d(material),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_match_a_fragment_in_any_letter_case() {
        let one = Names::parse(&json!("Explosion_"));
        assert!(one.matches("Explosion_Huge") && one.matches("EXPLOSION_light") && !one.matches("Merchant_Explo"));
        let list = Names::parse(&json!(["Lancer", "", "plasma"]));
        assert_eq!(list, Names(vec!["lancer".into(), "plasma".into()]), "lower case, empty fragments dropped");
        assert!(list.matches("Bullet_Plasma_Med"));
        assert!(Names::parse(&json!(3)).is_empty() && !Names::default().matches("anything"), "no fragments match nothing");
        assert_eq!(Names::parse_or(&Value::Null, &["Sail"]), Names(vec!["sail".into()]), "the default when absent");
        assert!(Names::parse_or(&json!([]), &["sail"]).is_empty(), "an empty list given stays empty");
    }

    #[test]
    fn the_first_matching_rule_wins() {
        let rules = [Names::parse(&json!("_Impact")), Names::parse(&json!(["cannon", "impact"]))];
        assert_eq!(first(&rules, "CannonBall_Heavy_IMPACT", |r| r), Some(0));
        assert_eq!(first(&rules, "Cannonball_Muzzle", |r| r), Some(1));
        assert_eq!(first(&rules, "Lightning", |r| r), None);
    }

    #[test]
    fn a_swap_replaces_the_material_and_keeps_the_rest() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<StandardMaterial>().init_asset::<Mesh>();
        let (mesh, old, new) = {
            let w = app.world_mut();
            let mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
            let mut mats = w.resource_mut::<Assets<StandardMaterial>>();
            (mesh, mats.add(StandardMaterial::default()), mats.add(StandardMaterial::default()))
        };
        let e = app.world_mut().spawn((Mesh3d(mesh.clone()), MeshMaterial3d(old))).id();
        let target = new.clone();
        app.world_mut()
            .run_system_once(move |mut c: Commands| {
                swap::<StandardMaterial, StandardMaterial>(&mut c, e, target.clone()).try_insert(Name::new("styled"));
            })
            .unwrap();
        let w = app.world();
        assert_eq!(w.entity(e).get::<MeshMaterial3d<StandardMaterial>>().map(|m| m.0.id()), Some(new.id()));
        assert_eq!(w.entity(e).get::<Mesh3d>().map(|m| m.0.id()), Some(mesh.id()));
        assert!(w.entity(e).contains::<Name>(), "the caller's marker goes on too");
    }

    use bevy::ecs::system::RunSystemOnce;
}
