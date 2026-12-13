//! The original's waypoint path controller (docs/re/asteroids.md "Belt motion in detail"), shared by everything that follows a
//! path the way belt rocks do: the follow modes, the side-test arrival, each object's own offset copy of a path, the
//! Find Closest Point start and the 0.5 s think clock with its creation stagger.
//!
//! Use: give the object a `PathFollower` (its own path from `offset_path`, the start index from `find_closest_point`, the mode).
//! Each tick, after the object's physics step, ask `due(now, n)` (n: the object's number in its kind's creation count); when it
//! is due, `think(position)` says what the controller decided: aim at a point, jump to the first point, or nothing. The caller
//! turns an aim into its own steering (a rock's thrust is the unit vector to the point).
use bevy::prelude::*;

/// Rule 'Follow Mode' (values: to end 0, end to end 1, loop 2, teleport loop 3).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PathMode {
    #[default]
    ToEnd,
    EndToEnd,
    Loop,
    /// At the last point the object jumps to the first and carries on (an open conveyor path).
    Teleport,
}

impl PathMode {
    pub fn parse(s: &str) -> Self {
        match s {
            "end to end" => Self::EndToEnd,
            "loop" => Self::Loop,
            "teleport loop" => Self::Teleport,
            _ => Self::ToEnd,
        }
    }
}

/// What one think of the controller decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Think {
    /// No path: the caller keeps its steering (a rock a ship touched flies away on its last push).
    Idle,
    /// Steer for this point (the current waypoint).
    Aim(Vec3),
    /// Teleport loop past the last point: put the object at this point (the path's first); index 0, its velocity and steering are
    /// kept until the next think.
    Teleport(Vec3),
}

/// One object's path follower: its own path, the index of the point it steers for, the mode, the direction (end to end) and its
/// think clock (started the first time `due` is asked, which is the tick the object first runs).
#[derive(Clone, Default)]
pub struct PathFollower {
    pub path: Vec<Vec3>,
    pub next: usize,
    pub mode: PathMode,
    /// False while an end-to-end path is travelled back (PROVISIONAL, unused by the retail data).
    pub backward: bool,
    clock: Option<crate::ship::ThinkClock>,
}

impl PathFollower {
    pub fn new(path: Vec<Vec3>, next: usize, mode: PathMode) -> Self {
        Self { path, next, mode, backward: false, clock: None }
    }
    /// Replaces the path, start index and mode (a new path rule); the think clock runs on.
    pub fn set(&mut self, path: Vec<Vec3>, next: usize, mode: PathMode) {
        (self.path, self.next, self.mode, self.backward) = (path, next, mode, false);
    }
    /// Drops the path for good (a rock a ship touched).
    pub fn clear(&mut self) {
        self.path.clear();
        self.next = 0;
    }
    /// Does the controller think at `now` (game seconds)? Every 0.5 s of game time (16 ticks, 0.528 s); the first call starts the
    /// clock with the stagger 0.05 s x (`number` mod 10), `number` the object's place in its kind's creation count
    /// (`ship::ThinkClock`, the captains' clock).
    pub fn due(&mut self, now: f32, number: usize) -> bool {
        self.clock.get_or_insert_with(|| crate::ship::ThinkClock::new(now, number)).due(now).is_some()
    }
    /// One think at position `pos`: move on to the next point once `pos` has crossed the line through the current one, apply the
    /// follow mode past the last point, and say where to steer. `to end` never reaches its last point (arrival radius 0), so the
    /// object keeps steering for it and hovers there.
    pub fn think(&mut self, pos: Vec3) -> Think {
        if self.path.is_empty() {
            return Think::Idle;
        }
        let last = self.path.len() - 1;
        let forward = !self.backward;
        self.next = self.next.min(last);
        if !(self.mode == PathMode::ToEnd && self.next == last && forward) && crossed(&self.path, self.next, pos, forward) {
            match (self.mode, forward) {
                (_, true) if self.next < last => self.next += 1,
                (PathMode::Loop, true) => self.next = 0,
                (PathMode::Teleport, true) => {
                    self.next = 0;
                    return Think::Teleport(self.path[0]);
                }
                // PROVISIONAL (unused by the retail data; the original's end-to-end arithmetic is faulty at the start end).
                (PathMode::EndToEnd, true) => {
                    self.backward = true;
                    self.next = last.saturating_sub(1);
                }
                (PathMode::EndToEnd, false) if self.next > 0 => self.next -= 1,
                (PathMode::EndToEnd, false) => {
                    self.backward = false;
                    self.next = 1.min(last);
                }
                _ => {}
            }
        }
        Think::Aim(self.path[self.next])
    }
}

fn flat(v: Vec3) -> Vec3 {
    v.with_y(0.0)
}

/// A flat direction turned 90 degrees to port (anticlockwise seen from above; Bevy x is starboard, -z forward).
fn port(d: Vec3) -> Vec3 {
    Vec3::new(d.z, 0.0, -d.x)
}

/// Compass bearing of a vector's horizontal part: radians clockwise from the game's forward axis (Bevy -z), 0 to 2 pi; 0 for a
/// vertical or zero vector.
pub fn bearing(v: Vec3) -> f32 {
    if v.x == 0.0 && v.z == 0.0 {
        return 0.0;
    }
    let a = bevy::math::ops::atan2(v.x, -v.z);
    if a < 0.0 { a + std::f32::consts::TAU } else { a }
}

/// The horizontal unit normal of path point `i` (paths of two points or more): at the two ends the segment direction turned to
/// port, inside the unit bisector of the two unit edge vectors (the corner's true angle bisector, edge lengths do not matter),
/// turned to face the same side as the end normals. PROVISIONAL: the turn to port (rather than starboard) is chosen so a rock
/// beside the first segment keeps its side; a collinear interior point has no bisector in the original (none in the shipped
/// belts: the smallest bend is 0.19 degrees), here it takes the port normal.
fn normal(path: &[Vec3], i: usize) -> Vec3 {
    let last = path.len() - 1;
    let unit = |v: Vec3| flat(v).normalize_or_zero();
    match i {
        0 => port(unit(path[1] - path[0])),
        _ if i == last => port(unit(path[last] - path[last - 1])),
        _ => {
            let (back, ahead) = (unit(path[i - 1] - path[i]), unit(path[i + 1] - path[i]));
            let side = port(ahead - back);
            match (back + ahead).try_normalize() {
                Some(b) if b.dot(side) < 0.0 => -b,
                Some(b) => b,
                None => port(ahead),
            }
        }
    }
}

/// The signed sideways distance L of `at` from a path (two points or more): d = the horizontal distance from `at` to the line through
/// its nearest path point P (3-D distance, first on ties) and P's neighbour (the next point, the previous for the last). With C the
/// foot of the perpendicular from `at` on that line, A = bearing(C - P) (0 when C = P) and B = bearing(at - P): L = -d when B > A,
/// else +d. So the sign depends on whether `at` lies ahead of P or behind it along the line, as in the original. The bearings ignore
/// height (exact for paths at height 0, as the shipped belts are; PROVISIONAL otherwise).
pub fn side_offset(path: &[Vec3], at: Vec3) -> f32 {
    let last = path.len() - 1;
    let near = (0..path.len()).min_by(|&a, &b| path[a].distance_squared(at).total_cmp(&path[b].distance_squared(at))).unwrap_or(0);
    let other = if near < last { near + 1 } else { near - 1 };
    let along = flat(path[other] - path[near]).normalize_or_zero();
    let rel = flat(at - path[near]);
    let foot = along * rel.dot(along);
    let d = (rel - foot).length();
    if bearing(rel) > bearing(foot) { -d } else { d }
}

/// The object's own copy of a path (docs/re/asteroids.md): every point moved horizontally by L x its normal (`side_offset`,
/// `normal`) and raised by the object's height. A path of fewer than two points is left as is.
pub fn offset_path(path: &[Vec3], at: Vec3) -> Vec<Vec3> {
    if path.len() < 2 {
        return path.to_vec();
    }
    let l = side_offset(path, at);
    (0..path.len()).map(|i| path[i] + normal(path, i) * l + Vec3::Y * at.y).collect()
}

/// The nearest path point (3-D, first on ties) whose bearing from `at`, in degrees, minus the bearing of the path's last point lies
/// strictly between -90 and +90, with no wrap handling (350 against 10 gives -340: rejected). None when no point qualifies.
pub fn closest_point(path: &[Vec3], at: Vec3) -> Option<usize> {
    let end = bearing(*path.last()? - at).to_degrees();
    (0..path.len()).filter(|&i| (bearing(path[i] - at).to_degrees() - end).abs() < 90.0).min_by(|&a, &b| path[a].distance_squared(at).total_cmp(&path[b].distance_squared(at)))
}

/// Find Closest Point for one member of a group: tried first from the group's centroid on the group's path; only if that finds a
/// point is the member's own path tried from its own position. Index 0 otherwise.
pub fn find_closest_point(group_path: &[Vec3], centroid: Vec3, own: &[Vec3], at: Vec3) -> usize {
    closest_point(group_path, centroid).and(closest_point(own, at)).unwrap_or(0)
}

/// Has `at` crossed the line through path point `i` (docs/re/asteroids.md)? Horizontal test: the line runs across the path
/// (perpendicular to the segment at the two ends, along the corner bisector inside) and a point counts as reached once `at` is on
/// the far side, however far from it. Exactly on the point has not crossed. Travelling back (end to end, PROVISIONAL) mirrors the
/// side. A path of fewer than two points is never reached (the original's distance test has radius 0).
pub fn crossed(path: &[Vec3], i: usize, at: Vec3, forward: bool) -> bool {
    let last = path.len().wrapping_sub(1);
    if path.len() < 2 || i > last {
        return false;
    }
    let unit = |v: Vec3| flat(v).normalize_or_zero();
    let along = match i {
        0 => unit(path[1] - path[0]),
        _ if i == last => unit(path[last] - path[last - 1]),
        // Neighbour bisector: the direction out of the previous point plus the direction into the next one, so the test line is
        // the bisector itself. (A collinear point has no bisector in the original and may never be reached; here the plain
        // perpendicular line serves: PROVISIONAL.)
        // A path that turns straight back at the point (out and back) has no bisector: the line across the leg coming in serves, so the
        // point is reached once passed rather than at once (PROVISIONAL: not in the shipped belts or paths).
        _ => match unit(path[i + 1] - path[i]) - unit(path[i - 1] - path[i]) {
            b if b.length_squared() < 1e-6 => unit(path[i] - path[i - 1]),
            b => b,
        },
    };
    let side = flat(at - path[i]);
    side != Vec3::ZERO && side.dot(if forward { along } else { -along }) >= 0.0
}

#[cfg(test)]
mod tests;
