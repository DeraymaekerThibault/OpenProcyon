//! Predicted course of the player ship, drawn like the original with HUD_Waypointline2 (an additive 64x128 dash texture) laid
//! along the path as one quad per dash. The point spacing, the stop rules and the fade follow the original (docs/re/hud.md,
//! "Course line"); PROVISIONAL: which HUD size is the dash's length, the colour falloff along the line and the end marker.
use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::mesh::Indices;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::{
    PlayerShip, Scenario, Ship,
    collision::{self, Obstacle},
    combat::{Health, Library},
    step,
};

// Retail hud.hdt, "Waypoint Path Segment Width" and "Segment Height": a dash's size across and along the path. PROVISIONAL: which
// of the two is the "dash size" in the point spacing below (the width gives about the spacing #717 had tuned by eye).
const TILE_W: f32 = 2.0;
const TILE_L: f32 = 6.0;
/// The original stores a course point each time the prediction has moved 2 x dash size + 3 from the last one; a dash is drawn on
/// every point but the first (the ship) and the last.
const SPACING: f32 = 2.0 * TILE_W + 3.0;
// Retail hud.hdt "Waypoint Path Fade In Time", "Visible Time" and "Fade Out Time" (s): after an order the line fades in, stays,
// then fades out. PROVISIONAL: these are read from the retail file rather than exported (hud.json keeps no element-level
// scalars), and only a new order (not a top-speed change) starts it again.
const FADE_IN: f32 = 2.0;
const VISIBLE: f32 = 6.0;
const FADE_OUT: f32 = 4.0;
const MARK: f32 = 9.0; // destination star size

#[derive(Component)]
pub struct Course;
/// Waypoint stars: 0 the course's (accept art), 1 plotted-but-not-accepted points (do-nothing art), 2 the plot's cancel X.
#[derive(Component)]
pub struct Marks(u8);
impl Marks {
    #[cfg(test)]
    pub fn test() -> Self {
        Marks(0)
    }
}

/// Movement type (`MainBar_BeginnerMovementTypeButton`): basic sends the ship at once; advanced plots a sequence of waypoints
/// that the player accepts (the check mark on the last point, or Enter) or cancels (the X beside it, or Backspace).
/// PROVISIONAL: button placement and keys are the remake's reading of the manual's "plot, then accept/cancel".
#[derive(Resource, Default)]
pub struct Plot {
    pub advanced: bool,
    pub pending: Vec<Vec3>,
}
impl Plot {
    /// World positions of the accept and cancel buttons of a pending plot.
    pub fn buttons(&self) -> Option<(Vec3, Vec3)> {
        let last = *self.pending.last()?;
        Some((last, last + Vec3::X * MARK * 1.4))
    }
    /// Which button a ground click at `p` presses: Some(true) accept, Some(false) cancel.
    pub fn pressed(&self, p: Vec3) -> Option<bool> {
        let (a, c) = self.buttons()?;
        if p.with_y(0.0).distance(a.with_y(0.0)) < MARK / 2.0 {
            Some(true)
        } else if p.with_y(0.0).distance(c.with_y(0.0)) < MARK / 2.0 {
            Some(false)
        } else {
            None
        }
    }
}

/// The selected ship's committed destination: a captain's order point, otherwise its waypoints.
pub fn destination_points(ship: &Ship, pilot: Option<&crate::ship::FleetPilot>) -> Vec<Vec3> {
    if let Some(p) = pilot.and_then(|p| p.destination) { vec![p] } else { ship.waypoints.clone() }
}

/// Packed so `update` stays within Bevy's system-parameter limit.
#[derive(SystemParam)]
pub struct CourseFrame<'w, 's> {
    fleets: Option<Res<'w, crate::ship::Fleets>>,
    primary: Query<'w, 's, Entity, With<PlayerShip>>,
    ships: Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static Transform,
            &'static Health,
            Has<crate::docking::Docker>,
            Option<&'static crate::interpolate::Interp>,
            Option<&'static crate::ship::FleetPilot>,
        ),
    >,
    obstacles: Query<'w, 's, (&'static Obstacle, Option<&'static Visibility>), Without<Ship>>,
    mission: Option<Res<'w, crate::campaign::Mission>>,
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cam: Query<'w, 's, (&'static Camera, &'static GlobalTransform)>,
    focus: crate::panels::UiFocus<'w, 's>,
}

pub fn update(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    lib: Res<Library>,
    frame: CourseFrame,
    course: Query<&Mesh3d, With<Course>>,
    marks: Query<(&Mesh3d, &Marks), Without<Course>>,
    plot: Option<Res<Plot>>,
    time: Res<Time>,
    mut kept: Local<Kept>,
) {
    let CourseFrame { fleets, primary, ships, obstacles, mission, window, cam, focus } = frame;
    let Ok(mesh) = course.single() else {
        let mesh = meshes.add(crate::fx::placeholder_mesh());
        let mat = mats.add(StandardMaterial {
            base_color_texture: Some(assets.load("hud/tex/hud_waypointline2.png")),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        });
        commands.spawn((Scenario, Course, Mesh3d(mesh), MeshMaterial3d(mat), Transform::default(), Visibility::default(), NoFrustumCulling));
        for (k, tex) in ["hud_waypoint_accept", "hud_waypoint_donothing", "hud_waypoint_decline"].into_iter().enumerate() {
            let mesh = meshes.add(crate::fx::placeholder_mesh());
            let mat = mats.add(StandardMaterial {
                base_color_texture: Some(assets.load(format!("hud/tex/{tex}.png"))),
                unlit: true,
                cull_mode: None,
                double_sided: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            commands.spawn((Scenario, Marks(k as u8), Mesh3d(mesh), MeshMaterial3d(mat), Transform::default(), Visibility::default(), NoFrustumCulling));
        }
        return;
    };
    let selected = fleets.as_deref().and_then(|f| f.selected).or_else(|| primary.iter().next());
    let Some(selected) = selected else {
        return;
    };
    // Switching ships starts the fade again so the destination marker and course are visible at once.
    if kept.ship != Some(selected) {
        *kept = Kept { ship: Some(selected), ..default() };
    }
    let Ok((_, ship, tf, health, docking, interp, pilot)) = ships.get(selected) else {
        return;
    };
    // The ship's state (speed, heading, helm) is the last tick's; its drawn `Transform` lies between ticks. The course is predicted
    // and followed from the tick's own pose, so the prediction replays the tick's motion; only the line's start is the drawn ship.
    let sim = interp.map_or(*tf, |i| i.sim_pose(tf));
    let none = Plot::default();
    let plot = plot.as_deref().unwrap_or(&none);
    let shown = !docking && !crate::panels::cinematic(mission.as_deref());
    let dest = destination_points(ship, pilot);
    let hover = if shown && !focus.blocks_hover() {
        window
            .single()
            .ok()
            .and_then(|w| w.cursor_position())
            .and_then(|cursor| cam.single().ok().and_then(|(camera, gt)| crate::view::cursor_ray(camera, gt, cursor)))
            .and_then(crate::view::ray_on_sea)
    } else {
        None
    };
    let mut line: Vec<Vec3> = vec![];
    let mut fade = 1.0;
    // A pending plot previews its course instead of the one being sailed. A captain with a destination but no waypoints yet (just
    // selected, or just ordered) still shows a course to that point.
    let plotted = !plot.pending.is_empty();
    let ship = &if plotted {
        Ship { waypoints: plot.pending.clone(), order: ship.order.max(crate::EngineOrder::Slow), ..ship.clone() }
    } else if ship.waypoints.is_empty() && !dest.is_empty() {
        Ship { waypoints: dest.clone(), order: ship.order.max(crate::EngineOrder::Slow), ..ship.clone() }
    } else {
        ship.clone()
    };
    if !ship.waypoints.is_empty() && shown {
        // Stop drawing where the ship's box would first touch scenery.
        let class = &lib.classes[ship.class];
        let mut path = kept.course(ship, sim, class, health, time.delta_secs());
        path[0] = *tf;
        // A plot being drawn is shown in full; the course sailed fades after its order.
        if !plotted {
            fade = kept.fade();
        }
        let scenery = collision::scenery(obstacles.iter());
        let keep = collision::clear_prefix(class.collision_bounds, &path, &scenery);
        line = path[..keep].iter().map(|t| t.translation + Vec3::Y * 0.1).collect();
    } else {
        kept.orders = None;
    }
    let (mut pos, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    let samples = if fade > 0.0 { dashes(&line) } else { vec![] };
    let n = samples.len();
    for (i, (p, t)) in samples.iter().enumerate() {
        let side = t.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let a = (1.0 - i as f32 / n as f32 * 0.4).clamp(0.0, 1.0);
        let k = pos.len() as u32;
        // texture v (black bands at its ends) runs along the path so the bands make the gaps; u across
        for (da, dc, u, v) in [(-1.0, -1.0, 0.0, 0.0), (1.0, -1.0, 0.0, 1.0), (1.0, 1.0, 1.0, 1.0), (-1.0, 1.0, 1.0, 0.0)] {
            pos.push((*p + *t * da * TILE_L / 2.0 + side * dc * TILE_W / 2.0).to_array());
            uv.push([u, v]);
            col.push([1.0, 1.0, 1.0, a * fade]);
        }
        idx.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    // Do not re-upload unchanged empty meshes every frame while docking or idle.
    crate::fx::set_ribbons_if_changed(&mut meshes, &mesh.0, pos, uv, col, idx);
    // Destination stars: green accept art at the selected ship's current destination (shown when switching to it); gold do-nothing
    // art under the mouse for a new order, and at plotted-but-not-accepted points. A pending plot keeps the accept star and cancel X
    // on its last point.
    for (m, Marks(kind)) in &marks {
        let mut points: Vec<Vec3> = match (kind, plot.buttons()) {
            (0, Some((accept, _))) => vec![accept],
            (0, None) => dest.clone(),
            (1, Some(_)) => plot.pending[..plot.pending.len() - 1].to_vec(),
            (2, Some((_, cancel))) => vec![cancel],
            _ => vec![],
        };
        if *kind == 1
            && let Some(p) = hover
        {
            points.push(p);
        }
        let (mut pos, mut uv, mut idx) = (vec![], vec![], vec![]);
        for w in points.iter().filter(|_| shown) {
            let k = pos.len() as u32;
            for (dx, dz, u, v) in [(-1.0, -1.0, 0.0, 0.0), (1.0, -1.0, 1.0, 0.0), (1.0, 1.0, 1.0, 1.0), (-1.0, 1.0, 0.0, 1.0)] {
                pos.push((*w + Vec3::new(dx, 0.15, dz) * MARK / 2.0).to_array());
                uv.push([u, v]);
            }
            idx.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        }
        if (!pos.is_empty() || meshes.get(&m.0).is_some_and(|m| m.count_vertices() > 0))
            && let Some(mut mm) = meshes.get_mut(&m.0)
        {
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            mm.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            mm.insert_indices(Indices::U32(idx));
        }
    }
}

/// The dashes along `line` (position, direction): one on every point but the first (the ship) and the last, each laid from the
/// point before it to the point after it.
fn dashes(line: &[Vec3]) -> Vec<(Vec3, Vec3)> {
    line.windows(3).map(|w| (w[1], (w[2] - w[0]).normalize_or_zero())).collect()
}

// The original's limits on a prediction: at most this many points or ticks, and it ends once the ship is stopped (below
// `STOPPED`) after the first `SETTLE_TICKS` ticks.
const MAX_POINTS: usize = 100;
const MAX_TICKS: usize = 3000;
const STOPPED: f32 = 0.01;
const SETTLE_TICKS: usize = 5;

/// Whether `wp` lies inside the circle the ship at `st` is turning on (radius `r`, on either beam).
fn inside_turn(st: &Transform, r: f32, wp: Vec3) -> bool {
    let beam = (st.rotation * Vec3::X).with_y(0.0).normalize_or_zero() * r;
    let p = st.translation;
    (p + beam).with_y(0.0).distance(wp.with_y(0.0)).min((p - beam).with_y(0.0).distance(wp.with_y(0.0))) < r
}

/// The ship's predicted path to its last waypoint: the real movement step run forward on the battle's own tick (`TICK_SECS`), so a
/// ship under the same orders sails the path it shows and the kept course (`Kept`) holds while it steers. A point is stored each
/// time the prediction has moved `SPACING` from the last one, plus the end. It stops, as the original does, at the last waypoint,
/// after `MAX_POINTS` points or `MAX_TICKS` ticks, once the ship has stopped, once it sails away from its final point on the last
/// leg, or once it has sailed a full turning circle with the waypoint inside that circle (a ship circling a point it cannot reach
/// shows one loop, not its dashes stacked lap over lap, #717). PROVISIONAL: free motion only (no drift/steer-away); the turning
/// radius is the predicted ship's own speed over its turn rate; "sails away" counts only after the ship has closed on the point
/// (a ship turning round to a point behind it first opens the distance).
fn predict(ship: &Ship, tf: Transform, class: &crate::combat::Class, health: &Health) -> Vec<Transform> {
    let (mut sim, mut st) = (ship.clone(), tf);
    let mut path = vec![st];
    let start = ship.waypoints.first().map_or(f32::INFINITY, |w| tf.translation.with_y(0.0).distance(w.with_y(0.0)));
    let (mut sailed, mut closest, mut closing) = (0.0, start, false);
    let mut legs = ship.waypoints.len();
    for tick in 1..=MAX_TICKS {
        let before = st.translation;
        step(&mut sim, &mut st, class, health, crate::TICK_SECS);
        sailed += before.distance(st.translation);
        let stored = path.last().map_or(before, |t| t.translation);
        let Some(&wp) = sim.waypoints.first() else {
            path.push(st);
            break;
        };
        let away = if sim.waypoints.len() == 1 {
            let d = st.translation.with_y(0.0).distance(wp.with_y(0.0));
            // a new last leg starts its own count
            if sim.waypoints.len() != legs {
                (closest, closing, legs) = (d, false, sim.waypoints.len());
            }
            closing |= d < closest;
            let away = closing && d > closest;
            closest = closest.min(d);
            away
        } else {
            false
        };
        let r = sim.speed.abs() / sim.ang_vel.abs().max(1e-6);
        let looped = sim.ang_vel.abs() > 1e-3 && sailed >= std::f32::consts::TAU * r && inside_turn(&st, r, wp);
        let stopped = tick > SETTLE_TICKS && sim.speed.abs() < STOPPED;
        let end = away || looped || stopped || tick == MAX_TICKS;
        if stored.distance(st.translation) >= SPACING || end {
            path.push(st);
        }
        if end || path.len() >= MAX_POINTS {
            break;
        }
    }
    path
}

/// The predicted course kept from one frame to the next. Predicting it afresh every frame from the moving ship made the whole curve
/// shift and shake for a moment after each order (#717). As in the original it is predicted again only for a new order (other
/// waypoints or engine order; reaching a waypoint does not count) or a change of the ship's top speed; the points the ship has
/// passed are dropped (PROVISIONAL: retail's handling of passed points is not measured; the line has faded out by then anyway).
#[derive(Default)]
pub struct Kept {
    /// Whose course this is; a change of selection starts the fade again.
    ship: Option<Entity>,
    /// The waypoints, engine order and top speed it was predicted for.
    orders: Option<(Vec<Vec3>, crate::EngineOrder, f32)>,
    path: Vec<Transform>,
    /// The last point the ship has passed.
    at: usize,
    /// Seconds since the order it shows.
    age: f32,
}
impl Kept {
    /// The course from the ship's position on: the kept prediction while it still holds, otherwise a new one.
    fn course(&mut self, ship: &Ship, tf: Transform, class: &crate::combat::Class, health: &Health, dt: f32) -> Vec<Transform> {
        let top = crate::ship::max_speed(ship, class, health);
        let order = self.orders.as_ref().is_some_and(|(w, o, _)| *o == ship.order && w.ends_with(&ship.waypoints));
        let speed = self.orders.as_ref().is_some_and(|(.., t)| (t - top).abs() < 1e-4);
        if order && speed && self.path.len() >= 2 {
            self.age += dt;
        } else {
            let age = if order { self.age + dt } else { 0.0 };
            *self = Kept { ship: self.ship, orders: Some((ship.waypoints.clone(), ship.order, top)), path: predict(ship, tf, class, health), at: 0, age };
        }
        while self.at + 1 < self.path.len() {
            let (a, b) = (self.path[self.at].translation, self.path[self.at + 1].translation);
            if (tf.translation - b).dot(b - a) <= 0.0 {
                break;
            }
            self.at += 1;
        }
        std::iter::once(tf).chain(self.path[(self.at + 1).min(self.path.len())..].iter().copied()).collect()
    }

    /// The line's opacity: fading in, shown, then fading out after the order.
    fn fade(&self) -> f32 {
        fade_at(self.age)
    }
}

fn fade_at(age: f32) -> f32 {
    if age < FADE_IN { age / FADE_IN } else { (1.0 - (age - FADE_IN - VISIBLE) / FADE_OUT).clamp(0.0, 1.0) }
}

/// The course plot the player is drawing.
pub fn plugin(app: &mut App) {
    app.init_resource::<Plot>();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(path: &[Transform]) -> f32 {
        let heading = |t: &Transform| crate::geom::heading_of(t.rotation * Vec3::NEG_Z);
        path.windows(2).map(|w| crate::geom::angdiff(heading(&w[1]), heading(&w[0])).abs()).sum()
    }

    #[test]
    fn a_ship_circling_its_point_predicts_one_loop_not_stacked_laps() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        // A point abeam, inside the turning circle at full speed.
        let ship = Ship { speed: 10.0, order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(10.0, 0.0, 0.0)], ..Ship::new(0, crate::Side::Player) };
        let (mut sim, mut st) = (ship.clone(), Transform::default());
        let mut free = vec![st];
        for _ in 0..600 {
            step(&mut sim, &mut st, &class, &health, 0.1);
            free.push(st);
        }
        assert!(!sim.waypoints.is_empty() && turned(&free) > 2.0 * std::f32::consts::TAU, "the case loops lap after lap");
        let path = predict(&ship, Transform::default(), &class, &health);
        assert!(path.len() < free.len(), "the prediction stops early");
        assert!(turned(&path) < std::f32::consts::TAU + 0.5, "about one full circle: {}", turned(&path));
    }

    #[test]
    fn the_kept_course_holds_still_while_the_ship_sails_it() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        let ship = Ship { speed: 10.0, order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(10.0, 0.0, 0.0)], ..Ship::new(0, crate::Side::Player) };
        let mut kept = Kept::default();
        let first = kept.course(&ship, Transform::default(), &class, &health, 0.0);
        let end = first.last().unwrap().translation;
        // sail it at a finer step than the battle tick, as the drawn ship does
        let (mut sim, mut st) = (ship.clone(), Transform::default());
        for frame in 1..=120 {
            step(&mut sim, &mut st, &class, &health, 1.0 / 60.0);
            let now = kept.course(&sim, st, &class, &health, 1.0 / 60.0);
            assert_eq!(now.last().unwrap().translation, end, "frame {frame}: the far end does not move");
            assert_eq!(now[0].translation, st.translation, "it starts at the ship");
            assert!(first.iter().any(|t| t.translation == now[1].translation), "frame {frame}: the rest is the kept prediction");
        }
        let far = Transform::from_xyz(200.0, 0.0, 0.0);
        let before = kept.path.clone();
        kept.course(&sim, far, &class, &health, 0.0);
        assert_eq!(kept.path, before, "only a new order or top speed predicts it again, not a ship off its course");
        let new_order = Ship { order: crate::EngineOrder::Slow, ..sim.clone() };
        kept.course(&new_order, far, &class, &health, 0.0);
        assert_ne!(kept.path, before, "another engine order, another prediction");
        assert_eq!(kept.age, 0.0, "a new order shows the line again");
        let hurt = Health { sections: health.sections.iter().map(|h| h * 0.1).collect(), core: health.core * 0.1, destroyed: false };
        let slower = crate::ship::max_speed(&new_order, &class, &hurt) != crate::ship::max_speed(&new_order, &class, &health);
        let before = kept.path.clone();
        kept.course(&new_order, far, &class, &hurt, 1.0);
        assert_eq!(kept.path != before, slower, "a top-speed change predicts it again");
        assert_eq!(kept.age, 1.0, "without restarting the fade");
    }

    #[test]
    fn a_ship_steering_round_its_loop_sails_the_course_it_was_shown() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        // The loop case: a point abeam, inside the turning circle, sailed on the battle tick as the game does.
        let ship = Ship { speed: 10.0, order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(10.0, 0.0, 0.0)], ..Ship::new(0, crate::Side::Player) };
        let mut kept = Kept::default();
        kept.course(&ship, Transform::default(), &class, &health, 0.0);
        let shown = kept.path.clone();
        assert!(shown.len() > 5, "a loop of points: {}", shown.len());
        let (mut sim, mut st) = (ship.clone(), Transform::default());
        let mut sailed = vec![];
        for tick in 1..3000 {
            step(&mut sim, &mut st, &class, &health, crate::TICK_SECS);
            sailed.push(st.translation);
            kept.course(&sim, st, &class, &health, crate::TICK_SECS);
            assert_eq!(kept.path, shown, "tick {tick}: steering round the loop, the course is not predicted again");
        }
        for p in &shown[1..] {
            assert!(sailed.iter().any(|s| s.distance(p.translation) < 1e-3), "the ship sails through {}", p.translation);
        }
    }

    #[test]
    fn a_dash_on_every_point_but_the_ends_laid_from_its_neighbours() {
        let line = [Vec3::ZERO, Vec3::new(0.0, 0.0, -7.0), Vec3::new(7.0, 0.0, -7.0), Vec3::new(14.0, 0.0, -7.0)];
        let d = dashes(&line);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].0, line[1]);
        assert!((d[0].1 - Vec3::new(1.0, 0.0, -1.0).normalize()).length() < 1e-5, "{:?}", d[0].1);
        assert_eq!(d[1], (line[2], Vec3::X));
        assert!(dashes(&line[..2]).is_empty(), "the ship and its end point alone draw nothing");
    }

    #[test]
    fn points_are_stored_every_spacing_and_the_line_fades_after_its_order() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        let ship = Ship { order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(0.0, 0.0, -150.0)], ..Ship::new(0, crate::Side::Player) };
        let path = predict(&ship, Transform::default(), &class, &health);
        let gaps: Vec<f32> = path.windows(2).map(|w| w[0].translation.distance(w[1].translation)).collect();
        assert!(gaps[..gaps.len() - 1].iter().all(|g| *g >= SPACING && *g < SPACING + 1.0), "{gaps:?}");
        assert!(path.len() <= MAX_POINTS);
        assert_eq!(fade_at(0.0), 0.0);
        assert_eq!(fade_at(1.0), 0.5);
        assert_eq!(fade_at(FADE_IN + VISIBLE), 1.0);
        assert_eq!(fade_at(FADE_IN + VISIBLE + FADE_OUT / 2.0), 0.5);
        assert_eq!(fade_at(FADE_IN + VISIBLE + FADE_OUT), 0.0);
    }

    #[test]
    fn a_point_behind_is_predicted_round_the_turn_to_it() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        let ship = Ship { speed: 5.0, order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(0.0, 0.0, 150.0)], ..Ship::new(0, crate::Side::Player) };
        let path = predict(&ship, Transform::default(), &class, &health);
        // opening the distance while it turns round does not end the line
        assert!(path.last().unwrap().translation.distance(Vec3::new(0.0, 0.0, 150.0)) < 75.0, "ends at {}", path.last().unwrap().translation);
    }

    #[test]
    fn a_reachable_point_is_predicted_to_the_end() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        let ship = Ship { order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(0.0, 0.0, -150.0)], ..Ship::new(0, crate::Side::Player) };
        let path = predict(&ship, Transform::default(), &class, &health);
        assert!(path.last().unwrap().translation.distance(Vec3::new(0.0, 0.0, -150.0)) < 20.0, "ends at {}", path.last().unwrap().translation);
    }

    #[test]
    fn destination_points_prefer_a_captain_order() {
        let ship = Ship { waypoints: vec![Vec3::X], ..Ship::new(0, crate::Side::Player) };
        assert_eq!(destination_points(&ship, None), vec![Vec3::X]);
        let pilot = crate::ship::FleetPilot { destination: Some(Vec3::Z * 10.0), ..Default::default() };
        assert_eq!(destination_points(&ship, Some(&pilot)), vec![Vec3::Z * 10.0]);
    }
}
