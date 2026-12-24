// Anything built: one scan per face. See scans/mod.rs for the inputs.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, visibility_range_dither},
};

// Scan::Turf in scans/mod.rs.
const TURF: i32 = 12;

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Season;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normals: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var arms: texture_2d_array<f32>;

fn blot(p: vec3<f32>) -> f32 {
    let a = sin(p.x * 1.7 + sin(p.z * 1.3 + p.y * 2.1) * 1.9);
    let b = sin(p.z * 2.3 + sin(p.y * 1.1 + p.x * 0.7) * 2.3);
    let c = sin(p.y * 2.9 + sin(p.x * 0.9 - p.z * 1.6) * 1.7);
    return (a + b + c) / 3.0;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    // Levels of detail dissolve into one another.
    @if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);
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

    // Turf is rough enough to hold snow where a wall sheds it.
    let hold = select(0.35, 0.12, layer == TURF);
    let snow = smoothstep(hold, hold + 0.4, N.y) * smoothstep(0.1, 0.7, season.snow * 1.3 - 0.4 * (1.0 - arm.r));
    let wet = season.wet * (1.0 - snow);
    // Broad unevenness that hides the repeat of a scan.
    let p = in.world_position.xyz;
    let uneven = 1.0 + 0.1 * blot(p * 0.9) + 0.07 * blot(p * 2.7);
    var colour = scan * in.color.rgb * uneven * (1.0 - 0.3 * wet);
    if layer == TURF {
        // Grass on a roof or a wall greens and withers with the month.
        let bright = dot(colour, vec3(0.2126, 0.7152, 0.0722));
        // The scan's yellow leaves would stand out as stains on a roof.
        colour = mix(colour, bright * vec3(0.92, 1.05, 0.42), 0.6);
        let withered = bright * vec3(1.25, 1.0, 0.62);
        colour = mix(colour * season.tint, withered, max(season.dry, 0.85 * min(season.snow * 1.5, 1.0)));
    }
    pbr.material.base_color = vec4(mix(colour, vec3(0.87, 0.865, 0.86), snow), in.color.a);
    pbr.material.perceptual_roughness = mix(max(arm.g, 0.3), 0.3, wet * 0.6);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion *= arm.r;

    // Shadows are looked up a little off the face: a wall uneven by a few
    // centimetres would otherwise throw torn patches of shade on itself.
    let away = distance(p, view.world_position);
    pbr.world_position = vec4(p + N * (0.03 + 0.0015 * min(away, 100.0)), 1.0);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
