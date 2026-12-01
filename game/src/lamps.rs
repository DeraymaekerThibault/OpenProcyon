//! Not retail: the point lights a mod places on scenery (`data/lights.json`) and on ships (`lights` in `ship.json`), read by
//! `data/lamps.rs`. Each is a child of its model, so a ship's lights move with it; a ship's light goes out when the section it names
//! is destroyed, and all of them when the ship is. Presentation only: the simulation never reads them. Part of the render profile's
//! look (render/mod.rs): only a profile with a `placed_lights` block spawns and lights them, so they come and go with the graphics mod
//! (the classic look has none). Without such data nothing is spawned and a battle is lit as before.
//!
//! Cost: these lights cast no shadows and each is cut off at its `range`. A light farther from the camera than its `view` distance
//! is off (it fades out over the last fifth of it), and of the rest at most the block's `budget` are lit at once: the ones whose reach comes
//! nearest the camera. Lights that are off are hidden, so the renderer neither clusters nor shades them. The farthest lit ones fade
//! out as they near the budget's cut, so no light is switched off in one frame as the camera moves.

use bevy::prelude::*;

use std::collections::HashMap;

use crate::data::crew_nodes::SceneryType;
use crate::data::lamps::Lamp;
use crate::{Health, Library, MainCamera, Ship};

/// At most this many placed lights are lit at once when the profile's block gives no `budget`. Engine choice (PROVISIONAL): a town's lamps around the camera plus a few ships'
/// lanterns, well inside what clustered lighting shades without a visible cost on a desktop GPU (measured in the pull request
/// that added it). A light's share of the screen, not this count, is what costs, hence also `data::lamps::MAX_RANGE`.
pub const DEFAULT_BUDGET: usize = 128;
/// The lit lights farther than this share of the cut-off distance fade out towards it. Engine choice.
const FADE_FROM: f32 = 0.75;
/// A light fades out over this last share of its `view` distance. Engine choice.
const VIEW_FADE: f32 = 0.2;
/// The flicker of light `n` starts this many seconds into the flicker, wrapping at [`PHASE_WRAP`], so lanterns do not pulse in step.
const PHASE_STEP: f32 = 0.37;
const PHASE_WRAP: f32 = 7.0;

/// The profile's `placed_lights` block switched on: how many may be lit at once, and the scenery lights by type (`data/lights.json`).
#[derive(Resource, Default)]
pub struct PlacedLights {
    pub budget: usize,
    pub scenery: HashMap<String, Vec<Lamp>>,
}

/// Switched on by the render profile (`render::plugin`) when its look has a `placed_lights` block.
pub fn plugin(app: &mut App, budget: usize) {
    let scenery = crate::data::lamps::load_scenery(crate::assets_dir());
    app.insert_resource(PlacedLights { budget, scenery }).add_systems(Update, ((light_ships, light_scenery), light_budget).chain());
}

/// A placed light: what it shines at full strength and what puts it out.
#[derive(Component, Clone, Debug)]
pub struct PlacedLight {
    pub lumens: f32,
    pub flicker: f32,
    pub phase: f32,
    /// Camera distance past which it is off.
    pub view: f32,
    /// The index of the parent ship's section it goes out with.
    pub section: Option<usize>,
}

/// The light entities of `lamps` under `parent`, shadowless and dark until [`light_budget`] lights them.
pub fn spawn(commands: &mut Commands, parent: Entity, lamps: &[Lamp]) {
    for (n, l) in lamps.iter().enumerate() {
        let light = PointLight { color: l.color, intensity: 0.0, range: l.range, radius: l.radius, shadow_maps_enabled: false, ..default() };
        let placed = PlacedLight { lumens: l.lumens, flicker: l.flicker, phase: n as f32 * PHASE_STEP % PHASE_WRAP, view: l.view, section: l.section };
        commands.spawn((light, placed, Transform::from_translation(l.pos), Visibility::Hidden, ChildOf(parent)));
    }
}

/// A ship that joins the battle gets its class's lights.
fn light_ships(mut commands: Commands, lib: Option<Res<Library>>, ships: Query<(Entity, &Ship), Added<Ship>>) {
    let Some(lib) = lib else { return };
    for (e, s) in &ships {
        if let Some(class) = lib.classes.get(s.class).filter(|c| !c.lamps.is_empty()) {
            spawn(&mut commands, e, &class.lamps);
        }
    }
}

/// Map scenery that is spawned gets its type's lights.
fn light_scenery(mut commands: Commands, placed: Res<PlacedLights>, scenery: Query<(Entity, &SceneryType), Added<SceneryType>>) {
    for (e, ty) in &scenery {
        if let Some(l) = placed.scenery.get(&ty.0) {
            spawn(&mut commands, e, l);
        }
    }
}

/// Whether a light is out: its ship is destroyed, or the section it names is.
fn is_out(light: &PlacedLight, health: Option<&Health>) -> bool {
    let Some(h) = health else { return false };
    h.destroyed || light.section.is_some_and(|s| h.sections.get(s).is_some_and(|hp| *hp <= 0.0))
}

/// How near a light's reach comes to the camera (0 when the camera is inside it): what decides which lights are lit.
fn reach_distance(camera: Vec3, at: Vec3, range: f32) -> f32 {
    (camera.distance(at) - range).max(0.0)
}

/// The share of its strength a light keeps at camera distance `d` for its `view` distance: full nearer than the last fifth, then
/// down to none at `view`.
fn view_fade(d: f32, view: f32) -> f32 {
    ((view - d) / (view * VIEW_FADE).max(1e-3)).clamp(0.0, 1.0)
}

/// The cut-off of `budget` lights by reach distance: the largest distance still lit, or None when every light fits.
fn cut_off(mut distances: Vec<f32>, budget: usize) -> Option<f32> {
    if distances.len() <= budget || budget == 0 {
        return (budget == 0 && !distances.is_empty()).then_some(-1.0);
    }
    let (_, nth, _) = distances.select_nth_unstable_by(budget - 1, f32::total_cmp);
    Some(*nth)
}

/// The share of its strength a lit light keeps at reach distance `d` under cut-off `cut`: full up to [`FADE_FROM`] of the cut,
/// then down to none at it.
fn fade(d: f32, cut: Option<f32>) -> f32 {
    let Some(cut) = cut else { return 1.0 };
    if d > cut {
        return 0.0;
    }
    let from = cut * FADE_FROM;
    if d <= from || cut <= 0.0 { 1.0 } else { 1.0 - (d - from) / (cut - from) }
}

/// Lights the `budget` placed lights nearest the camera among those within their `view` distance, at their strength times their
/// flicker times both fades; hides the others and every light that is out.
fn light_budget(
    time: Res<Time>,
    placed: Res<PlacedLights>,
    camera: Option<Single<&GlobalTransform, With<MainCamera>>>,
    mut lights: Query<(&PlacedLight, &GlobalTransform, &ChildOf, &mut PointLight, &mut Visibility)>,
    health: Query<&Health>,
) {
    let Some(camera) = camera else { return };
    let eye = camera.translation();
    // (reach distance, share left by the view fade) of a light that may be lit
    let distance = |p: &PlacedLight, at: &GlobalTransform, parent: &ChildOf, range: f32| {
        let seen = view_fade(eye.distance(at.translation()), p.view);
        (seen > 0.0 && !is_out(p, health.get(parent.parent()).ok())).then(|| (reach_distance(eye, at.translation(), range), seen))
    };
    let cut = cut_off(lights.iter().filter_map(|(p, at, parent, l, _)| distance(p, at, parent, l.range).map(|d| d.0)).collect(), placed.budget);
    let t = time.elapsed_secs();
    for (p, at, parent, mut light, mut vis) in &mut lights {
        let share = distance(p, at, parent, light.range).map_or(0.0, |(d, seen)| fade(d, cut) * seen);
        if share <= 0.0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let flicker = if p.flicker > 0.0 { 1.0 - p.flicker * crate::render::flicker_noise(t + p.phase) } else { 1.0 };
        light.intensity = p.lumens * share * flicker;
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn the_nearest_lights_within_the_budget_are_lit_and_the_farthest_of_them_fade() {
        assert_eq!(cut_off(vec![3.0, 1.0, 2.0], 5), None, "all fit: no cut");
        assert_eq!(cut_off(vec![5.0, 1.0, 4.0, 2.0, 3.0], 3), Some(3.0));
        assert_eq!(fade(1.0, None), 1.0);
        assert_eq!(fade(10.0, Some(8.0)), 0.0, "past the cut: dark");
        assert_eq!(fade(6.0, Some(8.0)), 1.0, "nearer than 3/4 of the cut: full");
        assert!((fade(7.0, Some(8.0)) - 0.5).abs() < 1e-6, "between: fading");
        assert_eq!(fade(0.0, Some(0.0)), 1.0, "the camera inside many lights keeps the budget's worth lit");
        assert_eq!(reach_distance(Vec3::ZERO, Vec3::X * 30.0, 25.0), 5.0);
        assert_eq!(reach_distance(Vec3::ZERO, Vec3::X * 10.0, 25.0), 0.0);
    }

    #[test]
    fn a_light_is_off_past_its_view_distance_and_fades_before_it() {
        assert_eq!(view_fade(50.0, 100.0), 1.0);
        assert!((view_fade(90.0, 100.0) - 0.5).abs() < 1e-5, "the last fifth fades");
        assert_eq!(view_fade(100.0, 100.0), 0.0);
        assert_eq!(view_fade(500.0, 100.0), 0.0);
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: DEFAULT_BUDGET, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let town = world.spawn(GlobalTransform::default()).id();
        let placed = |x: f32, w: &mut World| {
            let p = PlacedLight { lumens: 100.0, flicker: 0.0, phase: 0.0, view: 100.0, section: None };
            w.spawn((PointLight { range: 5.0, ..default() }, p, GlobalTransform::from_translation(Vec3::X * x), Visibility::Hidden, ChildOf(town))).id()
        };
        let (near, edge, far) = (placed(20.0, &mut world), placed(90.0, &mut world), placed(150.0, &mut world));
        world.run_system_once(light_budget).unwrap();
        assert_eq!(world.get::<PointLight>(near).unwrap().intensity, 100.0);
        assert!((world.get::<PointLight>(edge).unwrap().intensity - 50.0).abs() < 1e-3, "fading near its view distance");
        assert_eq!(world.get::<Visibility>(far), Some(&Visibility::Hidden), "past its view distance: off, and not clustered");
    }

    #[test]
    fn scenery_gets_the_lights_of_its_type() {
        let mut world = World::new();
        let lamp = Lamp { pos: Vec3::Z, color: Color::WHITE, lumens: 1.0, range: 5.0, radius: 0.0, flicker: 0.0, view: 100.0, section: None };
        world.insert_resource(PlacedLights { budget: 4, scenery: HashMap::from([("Town".to_string(), vec![lamp.clone(), lamp])]) });
        let town = world.spawn(SceneryType("Town".into())).id();
        let rock = world.spawn(SceneryType("Rock".into())).id();
        world.run_system_once(light_scenery).unwrap();
        assert_eq!(world.get::<Children>(town).map(|c| c.len()), Some(2));
        assert!(world.get::<Children>(rock).is_none());
    }

    #[test]
    fn a_light_goes_out_with_its_section_or_its_ship() {
        let on_mast = PlacedLight { lumens: 1.0, flicker: 0.0, phase: 0.0, view: 100.0, section: Some(1) };
        let anywhere = PlacedLight { section: None, ..on_mast.clone() };
        let h = |sections: Vec<f32>, destroyed: bool| Health { sections, core: 1.0, destroyed };
        assert!(!is_out(&on_mast, None), "scenery has no health");
        assert!(!is_out(&on_mast, Some(&h(vec![0.0, 5.0], false))), "another section lost");
        assert!(is_out(&on_mast, Some(&h(vec![5.0, 0.0], false))));
        assert!(!is_out(&anywhere, Some(&h(vec![0.0, 0.0], false))));
        assert!(is_out(&anywhere, Some(&h(vec![5.0, 5.0], true))));
    }

    #[test]
    fn placed_lights_are_lit_near_the_camera_and_hidden_when_out() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: DEFAULT_BUDGET, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let ship = world.spawn((Health { sections: vec![5.0, 5.0], core: 1.0, destroyed: false }, GlobalTransform::default())).id();
        let lamp = |x: f32, section| Lamp { pos: Vec3::X * x, color: Color::WHITE, lumens: 100.0, range: 10.0, radius: 0.0, flicker: 0.0, view: 100.0, section };
        world.run_system_once(move |mut c: Commands| spawn(&mut c, ship, &[lamp(5.0, None), lamp(20.0, Some(1))])).unwrap();
        let ids: Vec<Entity> = world.query_filtered::<Entity, With<PlacedLight>>().iter(&world).collect();
        for &e in &ids {
            assert!(!world.get::<PointLight>(e).unwrap().shadow_maps_enabled, "placed lights cast no shadows");
            let at = world.get::<Transform>(e).unwrap().translation;
            world.entity_mut(e).insert(GlobalTransform::from_translation(at));
        }
        world.run_system_once(light_budget).unwrap();
        for &e in &ids {
            assert_eq!(world.get::<Visibility>(e), Some(&Visibility::Inherited));
            assert_eq!(world.get::<PointLight>(e).unwrap().intensity, 100.0);
        }
        world.get_mut::<Health>(ship).unwrap().sections[1] = 0.0;
        world.run_system_once(light_budget).unwrap();
        let on_section = *ids.iter().find(|e| world.get::<PlacedLight>(**e).unwrap().section.is_some()).unwrap();
        assert_eq!(world.get::<Visibility>(on_section), Some(&Visibility::Hidden), "its section is destroyed");
        assert_eq!(ids.iter().filter(|e| world.get::<Visibility>(**e) == Some(&Visibility::Inherited)).count(), 1);
    }

    #[test]
    fn past_the_budget_the_farthest_lights_are_hidden() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: DEFAULT_BUDGET, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let town = world.spawn(GlobalTransform::default()).id();
        for n in 0..DEFAULT_BUDGET + 10 {
            let at = Vec3::X * (100.0 + n as f32);
            world.spawn((
                PointLight { range: 10.0, ..default() },
                PlacedLight { lumens: 1.0, flicker: 0.0, phase: 0.0, view: 1000.0, section: None },
                GlobalTransform::from_translation(at),
                Visibility::Hidden,
                ChildOf(town),
            ));
        }
        world.run_system_once(light_budget).unwrap();
        let mut lit: Vec<f32> =
            world.query::<(&GlobalTransform, &Visibility)>().iter(&world).filter(|(_, v)| **v == Visibility::Inherited).map(|(g, _)| g.translation().x).collect();
        lit.sort_by(f32::total_cmp);
        assert!(lit.len() < DEFAULT_BUDGET && lit.len() > DEFAULT_BUDGET / 2, "{} lit", lit.len());
        assert_eq!(lit[0], 100.0, "the nearest is lit");
        assert!(*lit.last().unwrap() < 100.0 + DEFAULT_BUDGET as f32, "the farthest are hidden");
    }
}
