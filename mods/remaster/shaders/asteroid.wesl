// Not retail: shading for the asteroid look (game/src/render/asteroids.rs; contract: `AsteroidUniform` there, our own work
// under the project licence). The retail rock has only a colour texture. The relief below is the surfaces block's
// (darker texels sit lower, crevices shade, brighter texels are a little smoother; the same math as surface.wesl, without
// a baked map). On top of that, where the profile asks: object-space grain, a per-rock tint, emissive seams and a cool
// rim. The vertex stage has already scaled and bulged the mesh. Strengths at 0 leave that term out. The engine does not
// put this material on a rock unless some strength is above 0.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_bindings::mesh,
    mesh_functions,
    mesh_view_bindings::view,
};
@if(BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;
@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};
@if(!BINDLESS)
import bevy_pbr::render::pbr_bindings::{base_color_texture, base_color_sampler};
import openprocyon::render::frame::frame;
import openprocyon::render::asteroid_noise::{field, noise3, seed01};

struct AsteroidLook {
    // x: detail, y: grain (cells per world unit), z: tint, w: vein brightness
    params: vec4<f32>,
    // rgb: vein colour, a: extra rim strength
    veins: vec4<f32>,
    // rgb: extra rim colour, a: displace (the vertex stage reads it)
    shape: vec4<f32>,
    // x: scale variance (the vertex stage reads it), y: surface bump, z: cavity, w: gloss
    surface: vec4<f32>,
    // rgb: the surfaces block's rim colour, a: its strength
    rim: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> rock: AsteroidLook;

fn rgb_luma(c: vec4<f32>) -> f32 {
    return dot(c.rgb, vec3<f32>(0.299, 0.587, 0.114));
}

@if(BINDLESS)
fn luma(slot: u32, uv: vec2<f32>) -> f32 {
    return rgb_luma(textureSample(bindless_textures_2d[material_indices[slot].base_color_texture], bindless_samplers_filtering[material_indices[slot].base_color_sampler], uv));
}
@if(BINDLESS)
fn colour_size(slot: u32) -> vec2<f32> {
    return vec2<f32>(textureDimensions(bindless_textures_2d[material_indices[slot].base_color_texture]));
}
@if(!BINDLESS)
fn luma(slot: u32, uv: vec2<f32>) -> f32 {
    return rgb_luma(textureSample(base_color_texture, base_color_sampler, uv));
}
@if(!BINDLESS)
fn colour_size(slot: u32) -> vec2<f32> {
    return vec2<f32>(textureDimensions(base_color_texture));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var id = 0u;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    id = in.instance_index;
    let tag = mesh[id].tag;
    let seed = seed01(tag);

@if(BINDLESS)
    let slot = mesh[id].material_and_lightmap_bind_group_slot & 0xffffu;
@if(!BINDLESS)
    let slot = 0u;
    let uv = in.uv;
    let size = colour_size(slot);
    let texel = 1.0 / max(size, vec2<f32>(1.0));
    let dpx = dpdx(in.world_position.xyz);
    let dpy = dpdy(in.world_position.xyz);
    let duvx = dpdx(uv);
    let duvy = dpdy(uv);
    let htex = luma(slot, uv);
    let hr = luma(slot, uv + vec2<f32>(texel.x, 0.0));
    let hl = luma(slot, uv - vec2<f32>(texel.x, 0.0));
    let hd = luma(slot, uv + vec2<f32>(0.0, texel.y));
    let hu = luma(slot, uv - vec2<f32>(0.0, texel.y));
    let slope = vec2<f32>(hr - hl, hd - hu) * 0.5;
    let below = clamp(((hr + hl + hd + hu) * 0.25 - htex) * 6.0, 0.0, 1.0);

    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);

    // texels per pixel: the texture relief is gone by the time four texels share a pixel (surface.wesl)
    let footprint = max(length(duvx * size), length(duvy * size));
    let tex_detail = 1.0 - smoothstep(1.0, 4.0, footprint);
    let n = pbr_input.N;
    let dp2perp = cross(dpy, n);
    let dp1perp = cross(n, dpx);
    let t = dp2perp * duvx.x + dp1perp * duvy.x;
    let b = dp2perp * duvx.y + dp1perp * duvy.y;
    let inv = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-30));
    let bump = rock.surface.y * tex_detail;
    pbr_input.N = normalize(n - bump * (slope.x * t * inv + slope.y * b * inv));
    let crevice = below * tex_detail;
    let shade = 1.0 - rock.surface.z * crevice;
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade, pbr_input.material.base_color.a);
    pbr_input.diffuse_occlusion = pbr_input.diffuse_occlusion * shade;
    let rough = pbr_input.material.perceptual_roughness * mix(1.0 + rock.surface.w, 1.0 - rock.surface.w, clamp(htex * 1.6, 0.0, 1.0));
    pbr_input.material.perceptual_roughness = clamp(rough + crevice * 0.2, 0.05, 1.0);

    // Mesh-local point, so the grain tumbles with the rock. The world matrix has no per-rock scale: that scale is in the
    // vertex, and this point is the one the vertex stage wrote, bulge included.
    let world_from_local = mesh_functions::get_world_from_local(id);
    let axes = mat3x3<f32>(world_from_local[0].xyz, world_from_local[1].xyz, world_from_local[2].xyz);
    let det = dot(axes[0], cross(axes[1], axes[2]));
    // WGSL has no matrix/scalar divide. A vanishing determinant (parallel axes) stays finite instead of Inf.
    let inv_det = select(0.0, sign(det) / max(abs(det), 1e-6), abs(det) > 1e-6);
    let inv_axes = transpose(mat3x3<f32>(cross(axes[1], axes[2]), cross(axes[2], axes[0]), cross(axes[0], axes[1]))) * inv_det;
    let local = inv_axes * (in.world_position.xyz - world_from_local[3].xyz);
    // cells per pixel: the grain fades out before it shimmers. Derivatives stay outside any branch.
    let fade = 1.0 - smoothstep(0.45, 1.3, length(dpx) * rock.params.y);
    let q = field(local, rock.params.y, seed);
    let h = noise3(q) * 0.65 + noise3(q * 2.7) * 0.35;
    let gx = dpdx(h);
    let gy = dpdy(h);
    // Uniform branch: a zero detail must not do `0 * NaN` (that is NaN, and the face goes black).
    if rock.params.x > 0.0 {
        let bumped = pbr_input.N - rock.params.x * fade * 2.0 * (gx * dpy - gy * dpx);
        if dot(bumped, pbr_input.N) > 0.5 * length(bumped) {
            pbr_input.N = normalize(bumped);
        }
    }
    let gain = rock.params.x * fade;
    let pit = clamp(0.55 - h, 0.0, 1.0);
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * (1.0 - gain * pit * 0.65), pbr_input.material.base_color.a);
    pbr_input.material.perceptual_roughness = clamp(pbr_input.material.perceptual_roughness + gain * (0.5 - h) * 0.4, 0.04, 1.0);

    if rock.params.z > 0.0 {
        let warm = vec3<f32>(1.06, 0.96, 0.86);
        let cool = vec3<f32>(0.84, 0.92, 1.06);
        let toward = mix(warm, cool, seed);
        let value = mix(0.92, 1.06, fract(seed * 7.13));
        pbr_input.material.base_color = vec4<f32>(mix(pbr_input.material.base_color.rgb, pbr_input.material.base_color.rgb * toward * value, rock.params.z), pbr_input.material.base_color.a);
    }

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    let to_cam = normalize(view.world_position.xyz - in.world_position.xyz);
    let fres = pow(1.0 - clamp(dot(pbr_input.N, to_cam), 0.0, 1.0), 3.0);
    let rim_rgb = rock.rim.rgb * rock.rim.a + rock.shape.rgb * rock.veins.a;
    out.color = vec4<f32>(out.color.rgb + rim_rgb * fres * view.exposure, out.color.a);

    if rock.params.w > 0.0 {
        // Coarser than a pixel at the mission-1 camera (a belt rock framed from about 95 units): a wide seam and a few glints.
        let seam = smoothstep(0.5, 0.68, noise3(field(local, rock.params.y * 1.6, seed) + vec3<f32>(0.0, 4.0, 9.0)));
        let glint = smoothstep(0.76, 0.9, noise3(field(local, rock.params.y * 2.6, seed) + vec3<f32>(2.0, 0.0, 5.0)));
        let pulse = 0.85 + 0.15 * sin(frame.clock.x * 0.6 + seed * 6.2831853);
        out.color = vec4<f32>(out.color.rgb + rock.veins.rgb * rock.params.w * (seam * 0.55 + glint) * pulse * fade * view.exposure, out.color.a);
    }

    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
