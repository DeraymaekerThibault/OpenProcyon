// Not retail: the retail smoke of the render profile (game/src/render/smoke.rs; contract: `PuffUniform` there, our own work
// under the project licence). Each quad is one retail smoke particle: its texture and vertex colour as the effect draws it,
// uv 0..1 across the quad, and uv_b = (the particle's seed 0..1, its age as a share of its life). The puff keeps the retail
// shape and colour, is shaded as a soft ball (lit on the sun's side, the sky's colour on the other, like the profile's own
// smoke in smoke.wesl), has its edge eaten by noise that curls and differs per particle and grows as it ages, and fades
// where it cuts into a hull or an island (the depth prepass), so a funnel's smoke no longer shows the sprite's straight edge.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    mesh_view_bindings::view,
};
import bevy_pbr::prepass::utils as prepass_utils;

// the battle clock and the sun (game/src/render/frame.rs)
import openprocyon::render::frame::frame;
import super::noise::noise;

struct Puff {
    // rgb: the shadowed side's colour, a: how much the light shades the puff (0 = the retail flat colour)
    shade: vec4<f32>,
    // x: how much of the edge the noise eats, y: world units of the fade into the scene (0 = off), z: noise curl a second
    look: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> puff: Puff;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // the retail texture times the effect's colour and alpha
    let base = pbr_input_from_standard_material(in, is_front).material.base_color;
    var seed = 0.5;
    var age = 0.5;
    @if(VERTEX_UVS_B) {
        seed = in.uv_b.x;
        age = clamp(in.uv_b.y, 0.0, 1.0);
    }
    let q = in.uv * 2.0 - 1.0;
    let s = seed * 97.0;
    let curl = frame.clock.y * puff.look.z;

    // a ragged edge that curls slowly, its own for each particle, eating further in as the puff ages
    let p = q * 1.6 + vec2<f32>(s, s * 0.61);
    let n = 0.6 * noise(p + vec2<f32>(curl, -age * 1.2)) + 0.4 * noise(p * 2.3 - vec2<f32>(age * 0.8, curl * 0.7));
    let cut = smoothstep(0.25, 0.75, n + 0.55 - length(q) * 0.6);
    var alpha = base.a * mix(1.0, cut, puff.look.x * (0.35 + 0.65 * age));

    // a ball's normal in the camera's frame, turned to the world
    let disc = clamp(q, vec2<f32>(-1.0), vec2<f32>(1.0));
    let z = sqrt(max(1.0 - dot(disc, disc), 0.0));
    let right = view.world_from_view[0].xyz;
    let up = view.world_from_view[1].xyz;
    let back = view.world_from_view[2].xyz;
    let normal = normalize(right * disc.x + up * disc.y + back * (z + 0.3));
    let lit = clamp(dot(normal, -frame.sun.xyz) * 0.6 + 0.4, 0.0, 1.0);
    let shaded = base.rgb * mix(puff.shade.rgb + vec3<f32>(0.08), frame.sun_color.rgb, lit) * (0.85 + 0.3 * n);
    let rgb = mix(base.rgb, shaded, puff.shade.a);

    // fade where the puff meets the scene in front of it, instead of a straight cut through a funnel or a hull
    @if(DEPTH_PREPASS) {
        if puff.look.y > 0.0 {
            let sd = prepass_utils::prepass_depth(in.position, 0u);
            if sd > 0.0 {
                let near = view.clip_from_view[3][2];
                alpha *= clamp((near / sd - near / in.position.z) / puff.look.y, 0.0, 1.0);
            }
        }
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, alpha);
    return out;
}
