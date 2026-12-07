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

// value noise that wraps every `period` cells along x (around a cone)
fn noise_wrap(p: vec2<f32>, period: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let x0 = i.x - period * floor(i.x / period);
    let x1 = (x0 + 1.0) - period * floor((x0 + 1.0) / period);
    let a = hash2(vec2<f32>(x0, i.y));
    let b = hash2(vec2<f32>(x1, i.y));
    let c = hash2(vec2<f32>(x0, i.y + 1.0));
    let d = hash2(vec2<f32>(x1, i.y + 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

// smooth 1D noise 0..1, one bump a unit, a different row for each `seed`
fn noise1(x: f32, seed: f32) -> f32 {
    let i = floor(x);
    return mix(hash2(vec2<f32>(i, seed)), hash2(vec2<f32>(i + 1.0, seed)), smoothstep(0.0, 1.0, x - i));
}
