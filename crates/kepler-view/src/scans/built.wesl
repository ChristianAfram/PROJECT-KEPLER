// Anything built: one scan per face. See scans/mod.rs for the inputs.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Season;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normals: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var arms: texture_2d_array<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    // Image rows run downwards, the surface upwards.
    let uv = in.uv * vec2(1.0, -1.0) / in.uv_b.y;
    let layer = i32(in.uv_b.x + 0.5);
    let scan = textureSample(colours, repeat, uv, layer).rgb;
    let arm = textureSample(arms, repeat, uv, layer).rgb;
    let n = textureSample(normals, repeat, uv, layer).xyz * 2.0 - 1.0;

    // The surface's own directions, from how uv runs over it.
    let N = normalize(pbr.world_normal);
    let px = dpdx(in.world_position.xyz);
    let py = dpdy(in.world_position.xyz);
    let ux = dpdx(in.uv);
    let uy = dpdy(in.uv);
    let a = cross(py, N);
    let b = cross(N, px);
    let T = a * ux.x + b * uy.x;
    let B = a * ux.y + b * uy.y;
    let size = inverseSqrt(max(max(dot(T, T), dot(B, B)), 1.0e-20));
    pbr.N = normalize(T * size * n.x + B * size * n.y + N * n.z);

    let snow = smoothstep(0.35, 0.75, N.y) * smoothstep(0.1, 0.7, season.snow * 1.3 - 0.4 * (1.0 - arm.r));
    let wet = season.wet * (1.0 - snow);
    let colour = scan * in.color.rgb * (1.0 - 0.3 * wet);
    pbr.material.base_color = vec4(mix(colour, vec3(0.82, 0.86, 0.92), snow), in.color.a);
    pbr.material.perceptual_roughness = mix(max(arm.g, 0.3), 0.3, wet * 0.6);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion *= arm.r;

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
