// Not retail: the depth-only draw in front of a see-through sail (game/src/sail_fade.rs, our own work under the project licence).
// It writes the depth of the sail's nearest cloth and no colour, so the sail's own colour draw that follows shows only that
// layer: the folds behind it, and the sail's far side, are not blended over it again. Texels the sail's art leaves empty write no depth.
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
};

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    if pbr_input.material.base_color.a < 0.05 {
        discard;
    }
    var out: FragmentOutput;
    out.color = vec4<f32>(0.0);
    return out;
}