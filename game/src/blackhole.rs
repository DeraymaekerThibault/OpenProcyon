//! Black holes (Terrain_BlackHole_*): the funnel mesh, the BlackHoleRibbons effect's particle systems (via fx/) and its
//! `Vortex` primitive, which fx/ cannot run. Behaviour as specified in docs/re/effects.md "Vortex"
//! (point spawn and update, trail segment init and update).
//! Everything ticks at the engine's 30 Hz. PROVISIONAL: ribbon texture mapping/blend and the point-effect orientation's
//! normalisation (unknown). The pull law (`Pull`, `Magnitude`) and the core, from retail measurements (docs/re/effects.md); what it acts
//! on and the field velocity it drives are `field.rs`.
use bevy::camera::visibility::NoFrustumCulling;
use bevy::math::ops;
use bevy::prelude::*;

use crate::{Scenario, assets_dir, fx};

use crate::TICK_SECS as TICK;
const SEG_LIFE: i32 = 300; // trail segment lifetime in ticks
const SEG_EVERY: i32 = 15; // ticks between trail segments
/// Hull term of the gravity pull: full-depth pull = Magnitude x min(HULL_GAIN x bow / Mass, MAX_HULL_FACTOR) units/s², bow being
/// the collision box's MaxExtents.y (read from the original, #643). Reproduces the Small hole's measured Cutter 4.50 (capped),
/// Frigate 1.21-1.26 and Man-O-War 0.99-1.04 with no fitted number. PROVISIONAL: that the length term is MaxExtents.y is an
/// inference from those three classes.
pub const HULL_GAIN: f32 = 0.31546;
/// No hull is pulled harder than this x Magnitude (4.5, 7.5 and 12.5 units/s² on the three holes): the cap binds for light hulls
/// (the Cutter, the `_Feather` hulls of missions 4 and 11).
pub const MAX_HULL_FACTOR: f32 = 0.0005;
/// The pull is turned this far off the line to the centre (clockwise seen from above), the same for every object: sideways /
/// inward = tan 15° = 0.27, as in every measured creep and fall, whatever the ship's heading.
const SWIRL_DEGREES: f32 = 15.0;

/// A hole's CUSTOMINFO `Magnitude` and `Radius` (Terrain_BlackHole_*.wot; retail values 9000/145, 15000/260, 25000/625).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    pub magnitude: f32,
    pub radius: f32,
}

/// Set on a ship the hole destroyed: the Game Summary credits nobody with it (retail: Ships Sunk stayed 0). The original names the
/// hole's owner as the killer; a hole has no owner here, so the kill goes to nobody.
#[derive(Component)]
pub struct Swallowed;

impl Pull {
    /// Retail values for a WOT type, or None for other terrain.
    pub fn for_terrain(terrain: &str) -> Option<Pull> {
        let (magnitude, radius) = match terrain.rsplit('_').next()? {
            "Small" => (9000.0, 145.0),
            "Med" => (15000.0, 260.0),
            "Big" => (25000.0, 625.0),
            _ => return None,
        };
        Some(Pull { magnitude, radius })
    }

    /// The core: at or inside this distance (3-D) the pull stops and the hole destroys ships and rocks (a torpedo is left alone).
    /// Exactly a quarter of the radius (measured 36.5 ± 0.5 on the Small hole).
    pub fn core(&self) -> f32 {
        self.radius / 4.0
    }

    /// Full-depth pull (units/s²) on a hull reaching `bow` forward of its origin (MaxExtents.y) with `mass`.
    pub fn strength(&self, bow: f32, mass: f32) -> f32 {
        self.magnitude * hull_factor(bow, mass)
    }

    /// Size of the pull's force at 3-D `distance` from the centre: zero beyond the radius and inside the core; in between
    /// Magnitude x min((1 - d/R) / 0.25, 1), full inside 0.75 R and falling linearly to 0 at R (measured ramp 36 units on the
    /// Small hole).
    pub fn force(&self, distance: f32) -> f32 {
        if distance >= self.radius || distance <= self.core() {
            return 0.0;
        }
        self.magnitude * ((1.0 - distance / self.radius) / 0.25).min(1.0)
    }

    /// Pull (units/s²) on a hull at `distance`: [`Pull::force`] through the hull term.
    pub fn accel(&self, distance: f32, bow: f32, mass: f32) -> f32 {
        self.force(distance) * hull_factor(bow, mass)
    }

    /// The force of a hole at `centre` on an object at `at` (Bevy axes), or None when the object is in the core. The force runs
    /// along the 3-D line to the centre turned 15° clockwise seen from above; the field routine keeps only its horizontal part.
    pub fn at(&self, centre: Vec3, at: Vec3) -> Option<Vec3> {
        let to_centre = centre - at;
        let distance = to_centre.length();
        if distance <= self.core() {
            return None;
        }
        Some(pull_dir(to_centre) * self.force(distance))
    }
}

/// Acceleration per unit of gravity force (a hole's or a gravity charge's Magnitude) on a hull reaching `bow` forward of its origin
/// (MaxExtents.y) with `mass`: min(HULL_GAIN x bow / Mass, MAX_HULL_FACTOR).
pub fn hull_factor(bow: f32, mass: f32) -> f32 {
    (HULL_GAIN * bow / mass).min(MAX_HULL_FACTOR)
}

/// Numbers of the effect's Vortex primitive plus the Wake_Hole trail it attaches to every point.
#[derive(Clone, Default)]
struct Params {
    spawn: f32,
    start: f32,
    kill: f32,
    rdelta: f32,
    ang0: f32,
    ang_add: f32,
    z_off: f32,
    z_add: f32,
    up: f32,
    high: f32,
    back: f32,
    out: f32,
    width: f32,
}

struct Seg {
    a: Vec3,
    b: Vec3,
    out: Vec3,
    back: Vec3,
    life: i32,
    alpha: f32,
}

struct Point {
    pos: Vec3,
    ang: f32,
    rad: f32,
    dang: f32,
    z7: f32,
    z8: f32,
    cd: i32,
    dead: bool,
    segs: Vec<Seg>,
}

#[derive(Component, Default)]
pub struct BlackHole {
    p: Params,
    pts: Vec<Point>,
    acc: f32,
    rng: u32,
    mesh: Option<Handle<Mesh>>,
}

impl BlackHole {
    fn f(&mut self) -> f32 {
        fx::lcg_unit(&mut self.rng)
    }
    fn jitter(&mut self) -> Vec3 {
        Vec3::new((self.f() * 2.0 - 1.0) * 0.07, (self.f() * 2.0 - 1.0) * 0.07, (self.f() * 2.0 - 1.0) * 0.02)
    }

    /// One engine tick, in hole-relative game axes (x starboard, y forward, z up).
    fn tick(&mut self) {
        let p = self.p.clone();
        if self.f() < p.spawn {
            let ang = (self.f() * 2.0 - 1.0) * std::f32::consts::PI;
            self.pts.push(Point {
                pos: Vec3::new(ops::cos(ang), ops::sin(ang), 0.0) * p.start - Vec3::Z * p.z_off,
                ang,
                rad: p.start,
                dang: p.ang0,
                z7: 0.0,
                z8: 0.0,
                cd: 0,
                dead: false,
                segs: vec![],
            });
        }
        let mut pts = std::mem::take(&mut self.pts);
        for pt in &mut pts {
            if !pt.dead {
                if pt.rad < p.kill {
                    pt.dead = true;
                }
                let old = pt.pos;
                pt.dang += p.ang_add;
                pt.rad -= p.rdelta;
                pt.ang += pt.dang;
                pt.z8 += p.z_add;
                pt.z7 += pt.z8;
                pt.pos = Vec3::new(ops::cos(pt.ang), ops::sin(pt.ang), 0.0) * pt.rad + Vec3::Z * (old.z - pt.z7);
                pt.cd -= 1;
                if pt.cd < 1 {
                    pt.cd = SEG_EVERY;
                    // The point's frame: forward = back toward where it was, up leans toward the centre and rises with height above the funnel.
                    let fwd = (old - pt.pos).try_normalize().unwrap_or(Vec3::Y);
                    let f = (1.0 - (-pt.pos.z).min(p.up) / p.up).clamp(0.0, 1.0);
                    let up = Vec3::new(-pt.pos.x, -pt.pos.y, f * p.high + p.up);
                    let right = fwd.cross(up).try_normalize().unwrap_or(Vec3::X);
                    let c = right * p.out;
                    pt.segs.push(Seg { a: pt.pos + c * p.width, b: pt.pos - c * p.width, out: c, back: fwd * p.back, life: SEG_LIFE, alpha: 0.0 });
                }
            }
            for i in 0..pt.segs.len() {
                let (ja, jb) = (self.jitter(), self.jitter());
                let s = &mut pt.segs[i];
                s.life -= 1;
                s.a += s.out + s.back + ja;
                s.b += -s.out + s.back + jb;
                s.alpha = if SEG_LIFE - s.life < 60 { (s.alpha + 1.0 / 60.0).min(1.0) } else { (s.alpha - 1.0 / 240.0).max(0.0) };
            }
            pt.segs.retain(|s| s.life > 0);
        }
        // A dead point takes its trail with it (the original frees the point's effect).
        pts.retain(|pt| !pt.dead);
        self.pts = pts;
    }
}

fn load(kind: &str) -> Option<Params> {
    let read = |n: &str| crate::data::try_json(&assets_dir().join(format!("fx/{n}.json")));
    let eft = read(&format!("BlackHoleRibbons_{kind}"))?;
    let v = eft["Primitive"].as_array()?.iter().find(|p| p["VORTEX_POINT_EFFECT_NAME"].is_string())?.clone();
    let wake = read(v["VORTEX_POINT_EFFECT_NAME"].as_str()?)?;
    let t = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    let w = |k: &str| wake["Primitive"][0][k].as_f64().unwrap_or(0.0) as f32;
    Some(Params {
        spawn: t("SPAWN_PROBABILITY"),
        start: t("START_RADIUS"),
        kill: t("KILL_RADIUS"),
        rdelta: t("RADIUS_DELTA"),
        ang0: t("ANGLE_DELTA_START"),
        ang_add: t("ANGLE_DELTA_CHANGE"),
        z_off: t("CENTER_Z_OFFSET"),
        z_add: t("Z_DELTA_DELTA_ADD") * 0.001, // the original scales this value by 0.001 on load
        up: t("UP_CHANGE"),
        high: t("HIGHT_POINT"),
        back: w("BackDrift"),
        out: w("OutDrift"),
        width: w("InitialWidth"),
    })
}

/// `terrain` is the WOT type ("Terrain_BlackHole_Small" | "_Med" | "_Big").
pub fn spawn(commands: &mut Commands, lib: &fx::FxLib, terrain: &str, pos: Vec3) {
    let kind = match terrain.rsplit('_').next() {
        Some("Med") => "Medium",
        Some("Big") => "Large",
        _ => "Small",
    };
    let Some(p) = load(kind) else { return };
    let mut hole =
        commands.spawn((Scenario, BlackHole { p, pts: vec![], acc: 0.0, rng: 0x1234_5678 ^ pos.x.to_bits(), mesh: None }, Transform::from_translation(pos), Visibility::default()));
    if let Some(pull) = Pull::for_terrain(terrain) {
        hole.insert(pull);
    }
    let e = hole.id();
    fx::spawn(commands, lib, &format!("BlackHoleRibbons_{kind}"), Some(e), Transform::IDENTITY, Transform::from_translation(pos), false);
}

/// Unit direction of a hole's pull along `to_centre` (object to centre): turned SWIRL_DEGREES clockwise seen from above.
fn pull_dir(to_centre: Vec3) -> Vec3 {
    // Bevy is y-up with game forward = -z, so clockwise seen from above is a negative turn about +y.
    Quat::from_rotation_y(-SWIRL_DEGREES.to_radians()) * to_centre.normalize_or_zero()
}

pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut holes: Query<(Entity, &mut BlackHole)>,
) {
    for (e, mut h) in &mut holes {
        if h.mesh.is_none() {
            let m = meshes.add(crate::fx::placeholder_mesh());
            let mat = mats.add(StandardMaterial {
                base_color_texture: Some(assets.load("fx/tex/fireblackhole.png")),
                unlit: true,
                cull_mode: None,
                double_sided: true,
                alpha_mode: AlphaMode::Add,
                ..default()
            });
            commands.entity(e).insert((Mesh3d(m.clone()), MeshMaterial3d(mat), NoFrustumCulling));
            h.mesh = Some(m);
        }
        h.acc += time.delta_secs().min(0.25);
        while h.acc >= TICK {
            h.acc -= TICK;
            h.tick();
        }
        let (mut pos, mut uv, mut col, mut idx) = (vec![], vec![], vec![], vec![]);
        for pt in &h.pts {
            if pt.segs.len() < 3 {
                continue; // the original draws a trail only once it has more than two segments
            }
            let base = pos.len() as u32;
            for (i, s) in pt.segs.iter().enumerate() {
                let v = i as f32 * 0.5;
                pos.extend([s.a, s.b].map(|g| [g.x, g.z, -g.y]));
                uv.extend([[0.0, v], [1.0, v]]);
                col.extend([[1.0, 1.0, 1.0, s.alpha]; 2]);
                if i > 0 {
                    let b = base + (i * 2) as u32;
                    idx.extend([b - 2, b - 1, b, b - 1, b + 1, b]);
                }
            }
        }
        if let Some(handle) = h.mesh.as_ref() {
            fx::set_ribbons_if_changed(&mut meshes, handle, pos, uv, col, idx);
        }
    }
}

#[cfg(test)]
mod tests;
