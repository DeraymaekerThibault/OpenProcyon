// Not retail: engine exhaust of the render profile (game/src/render/trails.rs; contract: `PlumeUniform` there, our own
// work under the project licence). Drawn additively (ONE/ONE: write
// unpremultiplied light, alpha ignored) on cones trailing astern of each
// engine: a long outer flame in the faction colour and a short white-hot inner core. The cone's u runs around it, v from
// the nozzle (0) to the tail (1). Dense where the camera looks through the cone's middle, licking tongues of flame at its
// outline, turbulence streaming astern, faint shock diamonds near the nozzle and a bright glow right at it; thrust scales
// all of it.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
};

// the battle clock (game/src/render/frame.rs)
import openprocyon::render::frame::frame;
import super::noise::noise_wrap;

struct Plume {
    // rgb: the hot core colour (linear, may exceed 1)
    core: vec4<f32>,
    // rgb: the flame colour, w: 1 for the inner core layer
    edge: vec4<f32>,
    // x: brightness, y: thrust (0..1, smoothed), z: the cone's world length (noise and diamonds), w: seed
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> plume: Plume;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let thrust = plume.params.y;
    let clock = frame.clock.y;
    let seed = plume.params.w;
    let inner = plume.edge.w;
    // MSAA can extrapolate the tail rim a little past v = 1; clamp so 1 - v never goes negative.
    let v = clamp(in.uv.y, 0.0, 1.0);
    let u = in.uv.x;

    // Turbulence streaming astern, faster with thrust. params.z is the cone's world length (0 when an older look left it unused):
    // the noise is spaced in the world, so a short cone does not pack it into dark dots and rings.
    let flow = clock * (2.5 + 5.0 * thrust);
    let span = select(19.2, plume.params.z, plume.params.z > 0.01);
    let n = 0.55 * noise_wrap(vec2<f32>(u * 8.0, v * span * 0.26 - flow + seed), 8.0) + 0.3 * noise_wrap(vec2<f32>(u * 16.0, v * span * 0.57 - flow * 1.6 + seed * 3.0), 16.0)
        + 0.15 * noise_wrap(vec2<f32>(u * 32.0, v * span * 1.2 - flow * 2.3 + seed * 7.0), 32.0);

    // Dense through the middle; the outline breaks into tongues of flame that lick further toward the tail.
    let to_cam = normalize(view.world_position.xyz - in.world_position.xyz);
    let facing = max(abs(dot(normalize(in.world_normal), to_cam)), 0.0);
    let body = smoothstep(0.05, 0.85, pow(facing, 1.3) + (0.25 + 0.35 * v) * (n - 0.5));

    // Shock diamonds: bright bands in the first half at high thrust, spaced in the world.
    let diamonds = 1.0 + 0.5 * thrust * pow(max(sin(v * span * 1.8 - clock * 1.5), 0.0), 6.0) * (1.0 - smoothstep(0.05, 0.5, v));
    // Bright at the nozzle, gone by the tail; the tail frays with the turbulence.
    let along = smoothstep(0.0, 0.02, v) * pow(max(1.0 - v, 0.0), 1.5) * smoothstep(0.0, 0.3, 1.0 - v + 0.3 * (n - 0.5));
    let nozzle = 2.0 * exp(-v * 16.0) * pow(facing, 2.0);

    // The outer flame is the faction colour, a little hotter in its middle; the inner core runs from white to that colour.
    let heat = select(pow(facing, 6.0) * pow(max(1.0 - v, 0.0), 4.0) * 0.4, pow(max(1.0 - v, 0.0), 1.5), inner > 0.5);
    let colour = mix(plume.edge.rgb, plume.core.rgb, clamp(heat, 0.0, 1.0));
    let glow = plume.params.x * (0.15 + 0.85 * thrust) * (body * along * (0.6 + 0.8 * n) * diamonds + nozzle * (0.3 + 0.7 * inner));

    var out: FragmentOutput;
    out.color = vec4<f32>(colour * glow, 1.0);
    return out;
}
