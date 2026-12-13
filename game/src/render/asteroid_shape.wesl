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

// Mesh-local. `tag` is the instance's MeshTag. Scale first, then a low-frequency bulge along the normal so the silhouette
// is not the authored mesh. The normal tilts with the bulge (a short finite difference) so the light agrees with the shape.
fn shape_vertex(position: vec3<f32>, normal: vec3<f32>, tag: u32) -> Shaped {
    var out: Shaped;
    let n = safe_normal(normal, vec3<f32>(0.0, 1.0, 0.0));
    let seed = seed01(tag);
    let scale = 1.0 + rock.surface.x * (seed * 2.0 - 1.0);
    let p = position * scale;
    out.position = p;
    out.normal = n;
    let amp = rock.shape.a;
    if amp <= 0.0 {
        return out;
    }
    let q = field(p, rock.params.y, seed);
    let h = noise3(q);
    // a step in mesh units; the same grain the fragment shades, so the broad darks sit in the broad hollows
    let e = 0.75;
    let hx = noise3(field(p + vec3<f32>(e, 0.0, 0.0), rock.params.y, seed));
    let hy = noise3(field(p + vec3<f32>(0.0, e, 0.0), rock.params.y, seed));
    let hz = noise3(field(p + vec3<f32>(0.0, 0.0, e), rock.params.y, seed));
    let g = vec3<f32>(hx - h, hy - h, hz - h) / e;
    out.position = p + n * ((h * 2.0 - 1.0) * amp);
    out.normal = safe_normal(n - g * amp * 2.0, n);
    return out;
}
