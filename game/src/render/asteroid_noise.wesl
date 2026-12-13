// Not retail: value noise for the asteroid look (game/src/render/asteroids.rs, our own work under the project licence).
// Object-space, so a repeated mesh can be shifted by its own seed and the grain stays glued to the rock as it tumbles.
// `shaders/asteroid.wesl` and `asteroid_shape.wesl` both call these; keep the two in step.

// A pseudo-random value 0..1 for a lattice point.
fn hash31(p: vec3<f32>) -> f32 {
    return fract(sin(dot(p, vec3<f32>(127.1, 311.7, 74.7))) * 43758.5453);
}

// Smooth value noise 0..1, one random value per unit cell.
fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i);
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));
    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// 0..1 from the mesh's tag (`MeshTag`, 1..9999). The same mix the vertex stage uses, so the bulge and the grain share a phase.
fn seed01(tag: u32) -> f32 {
    return fract(f32(tag) * 0.0001);
}

// Where this rock's noise lives: mesh-local position times `grain`, shifted by the seed so copies are not the same rock.
fn field(position: vec3<f32>, grain: f32, seed: f32) -> vec3<f32> {
    return position * grain + vec3<f32>(seed * 19.0, seed * 7.0, seed * 3.0);
}
