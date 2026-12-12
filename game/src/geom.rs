//! Shared geometry helpers (game axes: x = starboard, y = forward, z = up for data; Bevy world: -Z is the bow).
//! Every body here is the exact expression the call sites used, so replacing a site changes no bit of the result.

use bevy::math::ops;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Heading (as `Ship::heading`; 0 = bow along -Z, positive turns about +Y) of the direction `d`.
pub fn heading_of(d: Vec3) -> f32 {
    ops::atan2(-d.x, -d.z)
}

/// Signed difference `a - b` of two headings, wrapped to [-PI, PI).
pub fn angdiff(a: f32, b: f32) -> f32 {
    (a - b + PI).rem_euclid(TAU) - PI
}

/// Whether the direction `local` (in a mount's own frame, bow = -Z) lies inside a firing arc of total width `arc`.
pub fn arc_covers(local: Vec3, arc: f32) -> bool {
    ops::atan2(-local.x, -local.z).abs() <= arc / 2.0
}

/// Parameter (0..1) of the point of the segment nearest a point, given `rel` (point minus segment start) and the segment's
/// direction `ab`; 0 for a zero-length segment.
pub fn segment_t(rel: Vec3, ab: Vec3) -> f32 {
    if ab.length_squared() > 0.0 { (rel.dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 }
}

/// Distance from `p` to the segment `a`-`b`.
pub fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let t = segment_t(p - a, ab);
    p.distance(a + ab * t)
}

/// The point of the segment `a`-`b` nearest `p`, the segment's squared length floored at `floor` (so a degenerate segment
/// divides by `floor`, not by zero).
pub fn nearest_on_segment_floored(p: Vec3, a: Vec3, b: Vec3, floor: f32) -> Vec3 {
    let span = b - a;
    let along = ((p - a).dot(span) / span.length_squared().max(floor)).clamp(0.0, 1.0);
    a + span * along
}

/// A bounding sphere (centre in the body's frame, radius) placed by the body's transform: world centre, same radius.
pub fn world_sphere(sphere: (Vec3, f32), tf: &Transform) -> (Vec3, f32) {
    (tf.transform_point(sphere.0), sphere.1)
}

/// Surface distance between two bounding spheres (centre distance less both radii); <= 0 means contact.
pub fn surface_distance(a: (Vec3, f32), b: (Vec3, f32)) -> f32 {
    a.0.distance(b.0) - a.1 - b.1
}

/// The range test of the island scan (#955), meant for every scan and sight test (#954 moves the sight test, still strict, onto it):
/// the surface distance between the two bodies' bounding spheres is at most `range`. A volcano's candidate test measures centre
/// distance instead (`combat::islands`).
pub fn in_range(a: (Vec3, f32), b: (Vec3, f32), range: f32) -> bool {
    surface_distance(a, b) <= range
}
