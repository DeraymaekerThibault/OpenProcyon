// Not retail: vertex shaping for the asteroid look (game/src/render/asteroids.rs, our own work under the project licence).
// The engine ships this stage, the way it ships the sail's vertex stage: it moves the mesh the profile asked to vary, and the
// mod's `shaders/asteroid.wesl` only shades it. With `displace` and `vary` both 0 the vertex is the one the mesh authored.
// The uniform is `AsteroidUniform` in asteroids.rs; `shaders/asteroid.wesl` repeats the same fields.

import openprocyon::render::asteroid_noise::{field, noise3, seed01};

struct AsteroidLook {
    // x: detail, y: grain (cells per world unit), z: tint, w: vein brightness
    params: vec4<f32>,
    // rgb: vein colour, a: extra rim strength
    veins: vec4<f32>,
    // rgb: extra rim colour, a: displace amplitude (world units)
    shape: vec4<f32>,
    // x: scale variance (share), y: surface bump, z: cavity, w: gloss
    surface: vec4<f32>,
    // rgb: the surfaces block's rim colour, a: its strength
    rim: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> rock: AsteroidLook;

struct Shaped {
    position: vec3<f32>,
    normal: vec3<f32>,
}

fn safe_normal(n: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len = length(n);
    if len < 1e-5 {
        return fallback;
    }
    return n / len;
}

// Mesh-local. `tag` is the instance's MeshTag. The same steps as `displace` in asteroids.rs: keep them alike.
// The bulge is along the outward radial, not the face normal. The sun's shadow pass is depth-only, so Bevy does not
// give it vertex normals (`VERTEX_NORMALS` is set only for a normal prepass). Bulging that pass along a stand-in
// +Y and the colour pass along each face made the shadow the wrong shape, and whole faces fell into their own shadow.
fn shape_vertex(position: vec3<f32>, normal: vec3<f32>, tag: u32) -> Shaped {
    var out: Shaped;
    let seed = seed01(tag);
    let scale = 1.0 + rock.surface.x * (seed * 2.0 - 1.0);
    let p = position * scale;
    let radial = safe_normal(p, vec3<f32>(0.0, 1.0, 0.0));
    let base = safe_normal(normal, radial);
    out.position = p;
    out.normal = base;
    let amp = rock.shape.a;
    if amp <= 0.0 {
        return out;
    }
    let grain = max(rock.params.y, 0.02);
    let h = noise3(field(p, grain, seed));
    out.position = p + radial * ((h * 2.0 - 1.0) * amp);
    // Slope of that height across the surface, then a tilt that cannot turn the face away from its authored normal.
    let e = 0.75;
    let gx = (noise3(field(p + vec3<f32>(e, 0.0, 0.0), grain, seed)) - h) / e;
    let gy = (noise3(field(p + vec3<f32>(0.0, e, 0.0), grain, seed)) - h) / e;
    let gz = (noise3(field(p + vec3<f32>(0.0, 0.0, e), grain, seed)) - h) / e;
    let g = vec3<f32>(gx, gy, gz);
    var tilt = (g - base * dot(g, base)) * (amp * 2.0);
    let tilt_len = length(tilt);
    if tilt_len > 1.0 {
        tilt = tilt / tilt_len;
    }
    out.normal = safe_normal(base - tilt, base);
    if dot(out.normal, base) < 0.5 {
        out.normal = base;
    }
    return out;
}
