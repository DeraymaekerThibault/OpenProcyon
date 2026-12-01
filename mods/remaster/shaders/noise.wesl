// Not retail: value noise shared by the remaster's shaders (our own work under the project licence). A shader takes it with
// `import super::noise::{hash2, noise};` (the import resolves to this file in the mod's own `shaders/` folder).

// a pseudo-random value 0..1 for a cell
fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// smooth value noise 0..1, one random value per unit cell
fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), w.x), mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), w.x), w.y);
}
