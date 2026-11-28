//! Predicted course of the player ship, drawn like the original with HUD_Waypointline2 (an additive 64x128 dash texture) laid
//! along the path as one quad per dash. PROVISIONAL: dash width/length, colour fade and the end marker are tuned by eye.
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::Indices;
use bevy::prelude::*;

use crate::{
    PlayerShip, Scenario, Ship,
    collision::{self, Obstacle},
    combat::{Health, Library},
    step,
};

// One tile per PITCH of arc length: the 64x128 texture runs across the path (its long axis), so a tile is about twice as wide as long, with gaps between tiles.
const TILE_W: f32 = 2.4;
const TILE_L: f32 = 6.4;
const PITCH: f32 = 8.8;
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

pub fn update(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    lib: Res<Library>,
    player: Single<(&Ship, &Transform, &Health, Has<crate::docking::Docker>, Option<&crate::interpolate::Interp>), With<PlayerShip>>,
    obstacles: Query<(&Obstacle, Option<&Visibility>), Without<Ship>>,
    mission: Option<Res<crate::campaign::Mission>>,
    course: Query<&Mesh3d, With<Course>>,
    marks: Query<(&Mesh3d, &Marks), Without<Course>>,
    plot: Option<Res<Plot>>,
    mut odo: Local<(Vec3, f32)>, // (last ship position, distance travelled)
    mut kept: Local<Kept>,
) {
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
    let (ship, tf, health, docking, interp) = *player;
    // The ship's state (speed, heading, helm) is the last tick's; its drawn `Transform` lies between ticks. The course is predicted
    // and followed from the tick's own pose, so the prediction replays the tick's motion; only the line's start is the drawn ship.
    let sim = interp.map_or(*tf, |i| i.sim_pose(tf));
    let none = Plot::default();
    let plot = plot.as_deref().unwrap_or(&none);
    let shown = !docking && !crate::panels::cinematic(mission.as_deref());
    // Dots sit at fixed arc distances in odometer terms, so they stay put in the world and vanish under the ship as it passes.
    odo.1 += odo.0.distance(tf.translation);
    odo.0 = tf.translation;
    let mut line: Vec<Vec3> = vec![];
    let mut near = 0.0;
    // A pending plot previews its course instead of the one being sailed.
    let plotted = !plot.pending.is_empty();
    let ship = &if plotted { Ship { waypoints: plot.pending.clone(), order: ship.order.max(crate::EngineOrder::Slow), ..ship.clone() } } else { ship.clone() };
    if !ship.waypoints.is_empty() && shown {
        // Stop drawing where the ship's box would first touch scenery.
        let class = &lib.classes[ship.class];
        let mut path = kept.course(ship, sim, class, health);
        path[0] = *tf;
        let scenery = collision::scenery(obstacles.iter());
        let keep = collision::clear_prefix(class.collision_bounds, &path, &scenery);
        line = path[..keep].iter().map(|t| t.translation + Vec3::Y * 0.1).collect();
        near = class.radius.max(PITCH);
    } else {
        kept.orders = None;
    }
    let (mut pos, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
    let samples = dashes(&line, odo.1 % PITCH, near);
    let n = samples.len();
    for (i, (p, t)) in samples.iter().enumerate() {
        let side = t.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let a = (1.0 - i as f32 / n as f32 * 0.4).clamp(0.0, 1.0);
        let k = pos.len() as u32;
        // texture v (black bands at its ends) runs along the path so the bands make the gaps; u across
        for (da, dc, u, v) in [(-1.0, -1.0, 0.0, 0.0), (1.0, -1.0, 0.0, 1.0), (1.0, 1.0, 1.0, 1.0), (-1.0, 1.0, 1.0, 0.0)] {
            pos.push((*p + *t * da * TILE_L / 2.0 + side * dc * TILE_W / 2.0).to_array());
            uv.push([u, v]);
            col.push([1.0, 1.0, 1.0, a]);
        }
        idx.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    }
    // Do not re-upload unchanged empty meshes every frame while docking or idle.
    crate::fx::set_ribbons_if_changed(&mut meshes, &mesh.0, pos, uv, col, idx);
    // Destination stars (HUD_Waypoint_Accept) flat on the plane at every waypoint; a pending plot shows do-nothing stars with the
    // accept star and the cancel X at its last point.
    for (m, Marks(kind)) in &marks {
        let points: Vec<Vec3> = match (kind, plot.buttons()) {
            (0, Some((accept, _))) => vec![accept],
            (0, None) => ship.waypoints.clone(),
            (1, Some(_)) => plot.pending[..plot.pending.len() - 1].to_vec(),
            (2, Some((_, cancel))) => vec![cancel],
            _ => vec![],
        };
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

/// The dashes along `line` (position, direction): one every `PITCH` of arc, the first `PITCH - carried` from its start, none within
/// `near` of arc from the start. The start is the ship: its first stretch, to a sample of the course beside or just behind the
/// turning ship, points every way while it steers, and a dash on it flipped around (#717); the hull covers that stretch anyway.
fn dashes(line: &[Vec3], mut carried: f32, near: f32) -> Vec<(Vec3, Vec3)> {
    let (mut samples, mut arc) = (vec![], 0.0);
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        let mut d = PITCH - carried;
        while d <= len {
            if arc + d >= near {
                samples.push((a.lerp(b, d / len), (b - a).normalize_or_zero()));
            }
            d += PITCH;
        }
        carried = len - (d - PITCH);
        arc += len;
    }
    samples
}

/// Battle ticks between two samples of a predicted course (about 0.1 s).
const SAMPLE_TICKS: usize = 3;

/// The ship's predicted path to its last waypoint: the real movement step run forward so the curve shows the turning radius.
/// It runs the battle's own tick (`TICK_SECS`), so a ship under the same orders sails the path it shows, and the kept course
/// (`Kept`) is not predicted again while it steers; a coarser step put the helm's half-second decisions elsewhere on a turn, and the
/// line jumped as the ship left it. One sample every `SAMPLE_TICKS` ticks. PROVISIONAL: free motion only (no drift/steer-away), at
/// most 60 s, and it ends once the ship has turned a full circle, so a ship circling a point inside its turning radius shows one
/// loop instead of its dashes stacked lap over lap (#717; how far retail draws such a course is not measured).
fn predict(ship: &Ship, tf: Transform, class: &crate::combat::Class, health: &Health) -> Vec<Transform> {
    let (mut sim, mut st) = (ship.clone(), tf);
    let mut path = vec![st];
    let mut turned = 0.0;
    for tick in 1..=(60.0 / crate::TICK_SECS) as usize {
        let heading = sim.heading;
        step(&mut sim, &mut st, class, health, crate::TICK_SECS);
        turned += crate::geom::angdiff(sim.heading, heading).abs();
        let end = sim.waypoints.is_empty() || turned >= std::f32::consts::TAU;
        if tick % SAMPLE_TICKS == 0 || end {
            path.push(st);
        }
        if end {
            break;
        }
    }
    path
}

/// How far (units) the ship may stray from its kept prediction before the course is predicted again (PROVISIONAL).
const STRAY: f32 = 3.0;
/// How many prediction samples ahead of the last matched one the ship is looked for (0.1 s each).
const LOOK_AHEAD: usize = 40;

/// The predicted course kept from one frame to the next. Predicting it afresh every frame from the moving ship made the whole curve
/// shift and shake for a moment after each order, longest on a loop (#717): the sampled prediction and the sailed motion differ by a
/// little each frame. The course is predicted once per order and then followed: the part the ship has passed is dropped, and it is
/// predicted again only when the orders change (reaching a waypoint does not count), the ship strays more than `STRAY` from it, or it
/// reaches the end of a cut-off loop.
#[derive(Default)]
pub struct Kept {
    /// The waypoints and engine order it was predicted for.
    orders: Option<(Vec<Vec3>, crate::EngineOrder)>,
    path: Vec<Transform>,
    /// The prediction sample the ship was last matched to.
    at: usize,
}
impl Kept {
    /// The course from the ship's position on: the kept prediction while it still holds, otherwise a new one.
    fn course(&mut self, ship: &Ship, tf: Transform, class: &crate::combat::Class, health: &Health) -> Vec<Transform> {
        let same = self.orders.as_ref().is_some_and(|(w, o)| *o == ship.order && w.ends_with(&ship.waypoints));
        let end = self.path.len().min(self.at + LOOK_AHEAD);
        let near = (self.at..end)
            .map(|i| (i, self.path[i].translation.distance(tf.translation)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|&(i, d)| d <= STRAY && i + 1 < self.path.len());
        match near.filter(|_| same) {
            Some((i, _)) => self.at = i,
            None => *self = Kept { orders: Some((ship.waypoints.clone(), ship.order)), path: predict(ship, tf, class, health), at: 0 },
        }
        // The nearest sample may still be ahead of the ship; it is dropped only once the ship has passed it.
        let (a, b) = (self.path[self.at].translation, self.path[self.at + 1].translation);
        let from = if (tf.translation - a).dot(b - a) > 0.0 { self.at + 1 } else { self.at };
        std::iter::once(tf).chain(self.path[from..].iter().copied()).collect()
    }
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
        let first = kept.course(&ship, Transform::default(), &class, &health);
        let end = first.last().unwrap().translation;
        // sail it at a finer step than the prediction samples, as the game does
        let (mut sim, mut st) = (ship.clone(), Transform::default());
        for frame in 1..=120 {
            step(&mut sim, &mut st, &class, &health, 1.0 / 60.0);
            let now = kept.course(&sim, st, &class, &health);
            assert_eq!(now.last().unwrap().translation, end, "frame {frame}: the far end does not move");
            assert_eq!(now[0].translation, st.translation, "it starts at the ship");
            assert!(first.iter().any(|t| t.translation == now[1].translation), "frame {frame}: the rest is the kept prediction");
        }
        let far = Transform::from_xyz(200.0, 0.0, 0.0);
        let moved = kept.course(&sim, far, &class, &health);
        assert_ne!(moved.last().unwrap().translation, end, "a ship far off its course gets a new prediction");
        let new_order = Ship { order: crate::EngineOrder::Slow, ..sim.clone() };
        let before = kept.path.clone();
        kept.course(&new_order, far, &class, &health);
        assert_ne!(kept.path, before, "another engine order, another prediction");
    }

    #[test]
    fn a_ship_steering_round_its_loop_sails_the_course_it_was_shown() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        // The loop case: a point abeam, inside the turning circle, sailed on the battle tick as the game does.
        let ship = Ship { speed: 10.0, order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(10.0, 0.0, 0.0)], ..Ship::new(0, crate::Side::Player) };
        let mut kept = Kept::default();
        kept.course(&ship, Transform::default(), &class, &health);
        let shown = kept.path.clone();
        assert!(shown.len() > 20, "a loop of samples");
        let (mut sim, mut st) = (ship.clone(), Transform::default());
        for tick in 1..(shown.len() - 2) * SAMPLE_TICKS {
            step(&mut sim, &mut st, &class, &health, crate::TICK_SECS);
            kept.course(&sim, st, &class, &health);
            assert_eq!(kept.path, shown, "tick {tick}: steering round the loop, the course is not predicted again");
            if tick % SAMPLE_TICKS == 0 {
                assert!(st.translation.distance(shown[tick / SAMPLE_TICKS].translation) < 1e-3, "tick {tick}: the ship is on its course");
            }
        }
    }

    #[test]
    fn no_dash_near_the_ship_and_one_every_pitch_after() {
        let line = [Vec3::ZERO, Vec3::new(0.0, 0.0, -5.0), Vec3::new(3.0, 0.0, -100.0)];
        let arc = |p: Vec3| if p.z > -5.0 { -p.z } else { 5.0 + p.distance(line[1]) };
        let all = dashes(&line, 0.0, 0.0);
        assert!((arc(all[0].0) - PITCH).abs() < 1e-3 && all.windows(2).all(|w| (arc(w[1].0) - arc(w[0].0) - PITCH).abs() < 1e-3));
        let near = 20.0;
        let trimmed = dashes(&line, 0.0, near);
        assert!(trimmed.iter().all(|d| arc(d.0) >= near), "none within {near}");
        assert_eq!(trimmed[..], all[all.len() - trimmed.len()..], "the rest stay where they were");
    }

    #[test]
    fn a_reachable_point_is_predicted_to_the_end() {
        let class = crate::fixed_tests::synthetic_class();
        let health = Health::new(&class);
        let ship = Ship { order: crate::EngineOrder::Full, waypoints: vec![Vec3::new(0.0, 0.0, -150.0)], ..Ship::new(0, crate::Side::Player) };
        let path = predict(&ship, Transform::default(), &class, &health);
        assert!(path.last().unwrap().translation.distance(Vec3::new(0.0, 0.0, -150.0)) < 20.0, "ends at {}", path.last().unwrap().translation);
    }
}
