//! Not retail: the point lights a mod places on scenery (`data/lights.json`) and on ships (`lights` in `ship.json`), read by
//! `data/lamps.rs`. Each is a child of its model, so a ship's lights move with it; a ship's light goes out when the section it names
//! is destroyed, and all of them when the ship is. Presentation only: the simulation never reads them. Part of the render profile's
//! look (render/mod.rs): only a profile with a `placed_lights` block spawns and lights them, so they come and go with the graphics mod
//! (the classic look has none). Without such data nothing is spawned and a battle is lit as before.
//!
//! Cost: these lights cast no shadows and each is cut off at its `range`. A light farther from the camera than its `view` distance
//! is off (it fades out over the last fifth of it), and so is a light whose sphere of reach lies outside the camera's view: it lights
//! nothing on screen (Bevy culls such a light from its clusters too; this makes it take no place in the budget). Of the lights in
//! view at most the block's `budget` are lit at once: the ones whose reach comes nearest the camera. Lights that are off are hidden,
//! so the renderer neither clusters nor shades them. The farthest lit ones fade out as they near the budget's cut, and a light's
//! share of the budget eases over [`EASE_SECONDS`], so turning the camera neither switches a visible light off in one frame nor makes
//! lights pulse. The budget counts placed lights only; the render profile's effect lights (`render/lights.rs`) come on top.
//!
//! Past the budget a light is not simply dark: with `clusters` the share of its light the budget takes away goes to its cell of a
//! world grid (`cell` units a side), and the most telling cells are each lit by one light standing in for all of theirs (at their
//! light-weighted centre, their summed strength, reaching over the cell): a level of detail for lights, as for meshes. A town of
//! hundreds of lamps stays lit as a whole however the camera pans, and only the lamps near the camera light it lamp by lamp. The
//! cells are fixed in the world and their share of the pool eases like a light's, so the stand-ins neither jump nor blink.

use bevy::camera::primitives::{Frustum, Sphere};
use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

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
/// A light's share of the budget moves from none to full (or back) over this many seconds, so a change of the cut as the camera
/// turns is a fade, not a step. A light that comes into view starts at its share at once: it was off only because it lit nothing on
/// screen. PROVISIONAL engine choice: fast enough not to show as lights coming up behind a turn, slow enough to hide the cut moving.
pub const EASE_SECONDS: f32 = 0.25;
/// The flicker of the light with entity index `n` starts this many seconds into the flicker, wrapping at [`PHASE_WRAP`], so
/// lanterns do not pulse in step (two towns of the same type included).
const PHASE_STEP: f32 = 0.37;
const PHASE_WRAP: f32 = 7.0;

/// The profile's `placed_lights` block switched on: how many may be lit at once, how many cells past them are lit by a stand-in
/// and how big a cell is, and the scenery lights by type (`data/lights.json`).
#[derive(Resource, Default)]
pub struct PlacedLights {
    pub budget: usize,
    pub clusters: usize,
    pub cell: f32,
    pub scenery: HashMap<String, Vec<Lamp>>,
}

/// The `placed_lights` block's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub budget: usize,
    /// Stand-in lights for the cells of lights past the budget; 0 = those are dark.
    pub clusters: usize,
    /// A cell's side, world units.
    pub cell: f32,
}

impl Default for Budget {
    fn default() -> Self {
        Budget { budget: DEFAULT_BUDGET, clusters: 0, cell: DEFAULT_CELL }
    }
}

/// A cell's side when the profile names none. Engine choice (PROVISIONAL): about the reach of a town's brightest lamps, so a
/// stand-in lights about what its lamps did.
pub const DEFAULT_CELL: f32 = 30.0;
/// A stand-in's apparent source size, a share of the cell, for broad, soft highlights. Engine choice.
const CLUSTER_RADIUS: f32 = 0.25;

/// Switched on by the render profile (`render::plugin`) when its look has a `placed_lights` block. The budget runs once the
/// frame's transforms and the camera's view are final, and before Bevy propagates visibility, so it judges this frame's view.
pub fn plugin(app: &mut App, b: Budget) {
    let scenery = crate::data::lamps::load_scenery(crate::assets_dir());
    app.insert_resource(PlacedLights { budget: b.budget, clusters: b.clusters, cell: b.cell.max(1.0), scenery })
        .add_systems(Update, (light_ships, light_scenery))
        .add_systems(PostUpdate, light_budget.after(TransformSystems::Propagate).after(VisibilitySystems::UpdateFrusta).before(VisibilitySystems::VisibilityPropagate));
}

/// A placed light: what it shines at full strength and what puts it out.
#[derive(Component, Clone, Debug)]
pub struct PlacedLight {
    pub lumens: f32,
    pub flicker: f32,
    /// Camera distance past which it is off.
    pub view: f32,
    /// The index of the parent ship's section it goes out with.
    pub section: Option<usize>,
    /// The share of the budget it was lit at last frame, eased towards the cut's; None when it was not in the running (out of view,
    /// past its `view` distance, or out).
    pub shown: Option<f32>,
}

/// The light entities of `lamps` under `parent`, shadowless and dark until [`light_budget`] lights them.
pub fn spawn(commands: &mut Commands, parent: Entity, lamps: &[Lamp]) {
    for l in lamps {
        let light = PointLight { color: l.color, intensity: 0.0, range: l.range, radius: l.radius, shadow_maps_enabled: false, ..default() };
        let placed = PlacedLight { lumens: l.lumens, flicker: l.flicker, view: l.view, section: l.section, shown: None };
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
fn cut_off(distances: &mut [f32], budget: usize) -> Option<f32> {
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

/// Where light `e` starts in the flicker.
fn phase(e: Entity) -> f32 {
    e.index_u32() as f32 * PHASE_STEP % PHASE_WRAP
}

/// Moves `from` towards `to` by at most `step`.
fn approach(from: f32, to: f32, step: f32) -> f32 {
    from + (to - from).clamp(-step, step)
}

/// Whether a light at `at` reaching `range` can light anything the camera sees: Bevy's own test for clustering a light. Without a
/// frustum (a camera that has not been set up yet) every light counts as in view.
fn in_view(frustum: Option<&Frustum>, at: Vec3, range: f32) -> bool {
    frustum.is_none_or(|f| f.intersects_sphere(&Sphere { center: at.into(), radius: range }, true))
}

/// Lights the `budget` placed lights nearest the camera among those in its view and within their `view` distance, at their
/// strength times their flicker times both fades (the budget's eased); hides the others and every light that is out.
fn light_budget(
    time: Res<Time>,
    placed: Res<PlacedLights>,
    camera: Option<Single<(&GlobalTransform, Option<&Frustum>), With<MainCamera>>>,
    mut lights: Query<(Entity, &mut PlacedLight, &GlobalTransform, &ChildOf, &mut PointLight, &mut Visibility)>,
    health: Query<&Health>,
    // (light, reach distance, share left by the view fade) of each light in the running, and their reach distances
    mut running: Local<Vec<(Entity, f32, f32)>>,
    mut reaches: Local<Vec<f32>>,
    mut commands: Commands,
    mut stand_ins: Query<(&mut PointLight, &mut Transform, &mut GlobalTransform, &mut Visibility), (With<ClusterLight>, Without<PlacedLight>, Without<MainCamera>)>,
    mut pool: Local<Vec<Entity>>,
    mut cells: Local<HashMap<IVec3, Cell>>,
) {
    let Some(camera) = camera else { return };
    let (eye, frustum) = (camera.0.translation(), camera.1);
    running.clear();
    for (e, mut p, at, parent, light, mut vis) in &mut lights {
        let at = at.translation();
        let seen = view_fade(eye.distance(at), p.view);
        if seen > 0.0 && !is_out(&p, health.get(parent.parent()).ok()) && in_view(frustum, at, light.range) {
            running.push((e, reach_distance(eye, at, light.range), seen));
        } else {
            p.shown = None;
            vis.set_if_neq(Visibility::Hidden);
        }
    }
    reaches.clear();
    reaches.extend(running.iter().map(|r| r.1));
    let cut = cut_off(&mut reaches, placed.budget);
    let (t, step) = (time.elapsed_secs(), time.delta_secs() / EASE_SECONDS);
    for cell in cells.values_mut() {
        cell.clear();
    }
    for &(e, d, seen) in running.iter() {
        let Ok((_, mut p, at, _, mut light, mut vis)) = lights.get_mut(e) else { continue };
        let target = fade(d, cut);
        let shown = p.shown.map_or(target, |s| approach(s, target, step));
        p.shown = Some(shown);
        let share = shown * seen;
        // what the budget takes from this light goes to its cell's stand-in
        if placed.clusters > 0 && shown < 1.0 {
            let at = at.translation();
            cells.entry(cell_of(at, placed.cell)).or_default().add(at, light.color, p.lumens * (1.0 - shown) * seen, light.range);
        }
        if share <= 0.0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let flicker = if p.flicker > 0.0 { 1.0 - p.flicker * crate::render::flicker_noise(t + phase(e)) } else { 1.0 };
        light.intensity = p.lumens * share * flicker;
        vis.set_if_neq(Visibility::Inherited);
    }
    // No placed light (the menus, once a battle has gone): no stand-ins either, or this system, which runs on every screen, would make
    // a new pool on the menu each time the battle's (Scenario) went with it (#833).
    if placed.clusters == 0 || lights.is_empty() {
        return;
    }
    // the pool of stand-ins: made once a battle (they go with it), one per cell the budget lets light
    pool.retain(|e| stand_ins.contains(*e));
    while pool.len() < placed.clusters {
        pool.push(commands.spawn((crate::Scenario, ClusterLight, PointLight { shadow_maps_enabled: false, intensity: 0.0, ..default() }, Visibility::Hidden)).id());
    }
    let lit = rank_cells(&mut cells, eye, placed.clusters, step);
    for (k, &e) in pool.iter().enumerate() {
        let Ok((mut light, mut tf, mut gt, mut vis)) = stand_ins.get_mut(e) else { continue };
        match lit.get(k).and_then(|key| cells.get(key)) {
            Some(c) if c.lumens > 0.0 && c.shown > 0.0 => {
                let at = c.centre();
                light.intensity = c.lumens * c.shown;
                light.color = c.color();
                light.range = c.range + placed.cell * 0.87;
                light.radius = placed.cell * CLUSTER_RADIUS;
                *tf = Transform::from_translation(at);
                *gt = GlobalTransform::from_translation(at);
                vis.set_if_neq(Visibility::Inherited);
            }
            _ => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// A stand-in light for the lights of one cell past the budget.
#[derive(Component)]
pub struct ClusterLight;

/// What the lights of one world cell give up to the budget this frame, and the share of the stand-in pool the cell has (eased).
#[derive(Default, Debug, Clone)]
pub struct Cell {
    /// Summed lumens, the lumens-weighted sums of position and linear colour, the widest reach.
    lumens: f32,
    at: Vec3,
    rgb: Vec3,
    range: f32,
    pub shown: f32,
}

impl Cell {
    fn clear(&mut self) {
        (self.lumens, self.at, self.rgb, self.range) = (0.0, Vec3::ZERO, Vec3::ZERO, 0.0);
    }
    fn add(&mut self, at: Vec3, color: Color, lumens: f32, range: f32) {
        self.lumens += lumens;
        self.at += at * lumens;
        self.rgb += color.to_linear().to_vec3() * lumens;
        self.range = self.range.max(range);
    }
    fn centre(&self) -> Vec3 {
        self.at / self.lumens.max(1e-6)
    }
    fn color(&self) -> Color {
        let c = self.rgb / self.lumens.max(1e-6);
        Color::linear_rgb(c.x, c.y, c.z)
    }
    /// How much the cell's stand-in would show on screen: its strength over its squared distance.
    fn weight(&self, eye: Vec3) -> f32 {
        self.lumens / self.centre().distance_squared(eye).max(1.0)
    }
}

/// The cell of a world position.
fn cell_of(at: Vec3, cell: f32) -> IVec3 {
    (at / cell).floor().as_ivec3()
}

/// Eases each cell's share of the pool towards 1 for the `slots` cells that weigh most and 0 for the rest, forgets cells that
/// are empty and dark, and returns the cells to light, most telling first (at most `slots`).
fn rank_cells(cells: &mut HashMap<IVec3, Cell>, eye: Vec3, slots: usize, step: f32) -> Vec<IVec3> {
    let mut by_weight: Vec<(IVec3, f32)> = cells.iter().filter(|(_, c)| c.lumens > 0.0).map(|(k, c)| (*k, c.weight(eye))).collect();
    by_weight.sort_by(|a, b| b.1.total_cmp(&a.1));
    let chosen: std::collections::HashSet<IVec3> = by_weight.iter().take(slots).map(|k| k.0).collect();
    for (k, c) in cells.iter_mut() {
        let target = if chosen.contains(k) { 1.0 } else { 0.0 };
        c.shown = approach(c.shown, target, step);
    }
    cells.retain(|_, c| c.lumens > 0.0 || c.shown > 0.0);
    let mut lit: Vec<(IVec3, f32)> = cells.iter().filter(|(_, c)| c.shown > 0.0 && c.lumens > 0.0).map(|(k, c)| (*k, c.shown * c.weight(eye))).collect();
    lit.sort_by(|a, b| b.1.total_cmp(&a.1));
    lit.into_iter().take(slots).map(|k| k.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn the_nearest_lights_within_the_budget_are_lit_and_the_farthest_of_them_fade() {
        assert_eq!(cut_off(&mut [3.0, 1.0, 2.0], 5), None, "all fit: no cut");
        assert_eq!(cut_off(&mut [5.0, 1.0, 4.0, 2.0, 3.0], 3), Some(3.0));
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
            let p = PlacedLight { lumens: 100.0, flicker: 0.0, view: 100.0, section: None, shown: None };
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
        world.insert_resource(PlacedLights { budget: 4, scenery: HashMap::from([("Town".to_string(), vec![lamp.clone(), lamp])]), ..default() });
        let town = world.spawn(SceneryType("Town".into())).id();
        let rock = world.spawn(SceneryType("Rock".into())).id();
        world.run_system_once(light_scenery).unwrap();
        assert_eq!(world.get::<Children>(town).map(|c| c.len()), Some(2));
        assert!(world.get::<Children>(rock).is_none());
    }

    #[test]
    fn a_light_goes_out_with_its_section_or_its_ship() {
        let on_mast = PlacedLight { lumens: 1.0, flicker: 0.0, view: 100.0, section: Some(1), shown: None };
        let anywhere = PlacedLight { section: None, ..on_mast.clone() };
        let h = |sections: Vec<f32>, destroyed: bool| Health { sections, core: 1.0, destroyed, struck: false };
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
        let ship = world.spawn((Health { sections: vec![5.0, 5.0], core: 1.0, destroyed: false, struck: false }, GlobalTransform::default())).id();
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
                PlacedLight { lumens: 1.0, flicker: 0.0, view: 1000.0, section: None, shown: None },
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

    /// A camera at the origin looking along +x, its view as Bevy computes it.
    fn camera_looking_along_x() -> (GlobalTransform, Frustum) {
        use bevy::camera::CameraProjection;
        let at = GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::X, Vec3::Z));
        let clip = PerspectiveProjection { far: 2000.0, ..default() }.get_clip_from_view() * at.to_matrix().inverse();
        (at, Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&clip)))
    }

    #[test]
    fn lights_behind_the_camera_take_no_place_in_the_budget() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: 8, ..default() });
        world.spawn((MainCamera, camera_looking_along_x()));
        let town = world.spawn(GlobalTransform::default()).id();
        let placed = |x: f32, w: &mut World| {
            let p = PlacedLight { lumens: 1.0, flicker: 0.0, view: 1000.0, section: None, shown: None };
            w.spawn((PointLight { range: 5.0, ..default() }, p, GlobalTransform::from_translation(Vec3::X * x), Visibility::Hidden, ChildOf(town))).id()
        };
        // nearer lights behind the camera (their reach does not come back past it), more than the budget's worth
        let behind: Vec<Entity> = (0..20).map(|n| placed(-10.0 - n as f32, &mut world)).collect();
        let ahead: Vec<Entity> = (0..8).map(|n| placed(20.0 + n as f32, &mut world)).collect();
        world.run_system_once(light_budget).unwrap();
        let lit = |e: &&Entity| world.get::<Visibility>(**e) == Some(&Visibility::Inherited);
        assert_eq!(behind.iter().filter(lit).count(), 0, "out of view: off and no place in the budget");
        assert!(ahead.iter().filter(lit).count() >= 6, "the budget goes to the lights in view");
        assert_eq!(world.get::<PointLight>(ahead[0]).unwrap().intensity, 1.0, "the nearest in view at full strength");
        assert_eq!(world.get::<PlacedLight>(behind[0]).unwrap().shown, None);
    }

    #[test]
    fn a_light_eases_into_its_share_of_the_budget_but_starts_at_it_when_it_comes_into_view() {
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(EASE_SECONDS / 2.0));
        world.insert_resource(time);
        world.insert_resource(PlacedLights { budget: DEFAULT_BUDGET, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let town = world.spawn(GlobalTransform::default()).id();
        let placed = |x: f32, shown: Option<f32>, w: &mut World| {
            let p = PlacedLight { lumens: 100.0, flicker: 0.0, view: 1000.0, section: None, shown };
            w.spawn((PointLight { range: 5.0, ..default() }, p, GlobalTransform::from_translation(Vec3::X * x), Visibility::Hidden, ChildOf(town))).id()
        };
        let (was_dark, coming_into_view) = (placed(20.0, Some(0.0), &mut world), placed(30.0, None, &mut world));
        world.run_system_once(light_budget).unwrap();
        assert!((world.get::<PointLight>(was_dark).unwrap().intensity - 50.0).abs() < 1e-3, "half way after half the ease");
        assert_eq!(world.get::<PlacedLight>(was_dark).unwrap().shown, Some(0.5));
        assert_eq!(world.get::<PointLight>(coming_into_view).unwrap().intensity, 100.0, "never seen off: lit at once");
        assert_ne!(phase(was_dark), phase(coming_into_view), "lanterns do not flicker in step");
        assert_eq!(approach(1.0, 0.0, 0.3), 0.7);
        assert_eq!(approach(0.9, 1.0, 0.3), 1.0);
    }

    #[test]
    fn past_the_budget_a_cell_of_lights_is_lit_by_one_stand_in_with_their_strength() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: 2, clusters: 4, cell: 30.0, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let town = world.spawn(GlobalTransform::default()).id();
        let lamp = |x: f32, w: &mut World| {
            let p = PlacedLight { lumens: 100.0, flicker: 0.0, view: 1000.0, section: None, shown: None };
            w.spawn((
                PointLight { range: 10.0, color: Color::linear_rgb(1.0, 0.5, 0.0), ..default() },
                p,
                GlobalTransform::from_translation(Vec3::X * x),
                Visibility::Hidden,
                ChildOf(town),
            ))
            .id()
        };
        // two lamps near the camera, three far ones in one cell
        for x in [5.0, 8.0, 301.0, 305.0, 309.0] {
            lamp(x, &mut world);
        }
        // one system, as in the game: its pool lasts from frame to frame
        let budget = world.register_system(light_budget);
        world.run_system(budget).unwrap();
        world.flush();
        // a second later the far cell's stand-in has eased in
        world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs(1));
        world.run_system(budget).unwrap();
        let stand_ins: Vec<(PointLight, GlobalTransform, Visibility)> =
            world.query_filtered::<(&PointLight, &GlobalTransform, &Visibility), With<ClusterLight>>().iter(&world).map(|(l, g, v)| (*l, *g, *v)).collect();
        assert_eq!(stand_ins.len(), 4, "the pool");
        let lit: Vec<_> = stand_ins.iter().filter(|s| s.2 == Visibility::Inherited).collect();
        assert_eq!(lit.len(), 1, "one cell past the budget: one stand-in");
        let (light, at, _) = lit[0];
        assert!((light.intensity - 300.0).abs() < 1e-3, "the far lamps' summed strength: {}", light.intensity);
        assert!((at.translation().x - 305.0).abs() < 1e-3, "at their centre");
        assert_eq!(light.color, Color::linear_rgb(1.0, 0.5, 0.0));
        assert!(light.range > 10.0, "reaching over the cell");
    }

    #[test]
    fn the_cells_that_weigh_most_take_the_pool_and_ease_in_and_out() {
        let mut cells: HashMap<IVec3, Cell> = HashMap::new();
        let mut put = |k: i32, lumens: f32, x: f32| cells.entry(IVec3::new(k, 0, 0)).or_default().add(Vec3::X * x, Color::WHITE, lumens, 5.0);
        put(0, 100.0, 50.0);
        put(1, 100.0, 500.0);
        put(2, 1000.0, 100.0);
        let lit = rank_cells(&mut cells, Vec3::ZERO, 2, 1.0);
        assert_eq!(lit, vec![IVec3::new(2, 0, 0), IVec3::new(0, 0, 0)], "strength over squared distance");
        assert_eq!(cells[&IVec3::new(1, 0, 0)].shown, 0.0);
        // a cell that drops out eases out over the steps, not at once
        for c in cells.values_mut() {
            c.clear();
        }
        cells.entry(IVec3::new(1, 0, 0)).or_default().add(Vec3::X * 500.0, Color::WHITE, 100.0, 5.0);
        cells.entry(IVec3::new(2, 0, 0)).or_default().add(Vec3::X * 100.0, Color::WHITE, 1000.0, 5.0);
        let _ = rank_cells(&mut cells, Vec3::ZERO, 2, 0.5);
        assert_eq!(cells[&IVec3::new(1, 0, 0)].shown, 0.5, "coming in");
        assert_eq!(cells[&IVec3::new(0, 0, 0)].shown, 0.5, "its lights gone, going out over the steps");
        let _ = rank_cells(&mut cells, Vec3::ZERO, 2, 0.5);
        assert!(!cells.contains_key(&IVec3::new(0, 0, 0)), "empty and dark: forgotten");
    }

    #[test]
    fn without_clusters_lights_past_the_budget_stay_dark() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(PlacedLights { budget: 1, clusters: 0, ..default() });
        world.spawn((MainCamera, GlobalTransform::default()));
        let town = world.spawn(GlobalTransform::default()).id();
        for x in [5.0, 300.0] {
            let p = PlacedLight { lumens: 100.0, flicker: 0.0, view: 1000.0, section: None, shown: None };
            world.spawn((PointLight { range: 10.0, ..default() }, p, GlobalTransform::from_translation(Vec3::X * x), Visibility::Hidden, ChildOf(town)));
        }
        world.run_system_once(light_budget).unwrap();
        world.flush();
        assert_eq!(world.query_filtered::<(), With<ClusterLight>>().iter(&world).count(), 0, "no pool, as before");
    }
}
