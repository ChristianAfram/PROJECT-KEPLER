// The ground: scans blended by what the valley is made of, the season and the
// weather. See scans/mod.rs for the inputs.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Season;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normals: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var arms: texture_2d_array<f32>;

@group(constants::MATERIAL_BIND_GROUP) @binding(105) var worn_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var clamped: sampler;

// As in worn.rs.
const SPAN_M: f32 = 2048.0;

const GRASS: i32 = 0;
const SPARSE: i32 = 1;
const WITHERED: i32 = 2;
const FOREST: i32 = 3;
const SOIL: i32 = 4;
const PATH: i32 = 5;
const ROCK: i32 = 6;
const GRAVEL: i32 = 7;
const SNOW: i32 = 8;
const COBBLES: i32 = 9;

fn hash(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

struct Sum { colour: vec3<f32>, normal: vec3<f32>, arm: vec3<f32>, weight: f32 }

// One scan, seen at two scales so that its repeat does not show.
fn lay(sum: ptr<function, Sum>, layer: i32, at: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>,
       metres: f32, weight: f32, far: f32, tint: vec3<f32>) {
    if weight < 0.004 { return; }
    let s = 1.0 / metres;
    let wide = s * 0.173;
    let turned = vec2(at.x * 0.8 - at.y * 0.6, at.x * 0.6 + at.y * 0.8) * wide;
    let near_colour = textureSampleGrad(colours, repeat, at * s, layer, dx * s, dy * s).rgb;
    let wide_colour = textureSampleGrad(colours, repeat, turned, layer, dx * wide, dy * wide).rgb;
    let arm = textureSampleGrad(arms, repeat, at * s, layer, dx * s, dy * s).rgb;
    let n = textureSampleGrad(normals, repeat, at * s, layer, dx * s, dy * s).xyz * 2.0 - 1.0;
    // Crevices give way first, so that edges between scans follow their relief.
    let w = weight * (0.35 + arm.r);
    (*sum).colour += mix(near_colour, wide_colour, 0.35 + 0.4 * far) * tint * w;
    (*sum).normal += n * w;
    (*sum).arm += arm * w;
    (*sum).weight += w;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let made_of = in.color;
    let at = in.world_position.xz;
    let dx = dpdx(at);
    let dy = dpdy(at);
    let far = smoothstep(200.0, 3000.0, distance(in.world_position.xyz, view.world_position));

    // Patches from the size of a garden to that of a farm.
    let broad = noise(at / 610.0) * 0.6 + noise(at / 173.0) * 0.4;
    let small = noise(at / 37.0) * 0.6 + noise(at / 9.0) * 0.4;
    let steep = 1.0 - in.world_normal.y;

    // Lanes, cobbles, fields and yards, their edges frayed by the relief of the ground.
    let map = vec2(at.x, -at.y) / SPAN_M + 0.5;
    let inside = f32(all(abs(map - 0.5) < vec2(0.499)));
    let fray = 0.22 * (noise(at / 1.7) - 0.5) + 0.12 * (noise(at / 0.4) - 0.5);
    let worn = inside * smoothstep(vec4(0.42), vec4(0.6), textureSampleLevel(worn_map, clamped, map, 0.0) + fray);
    let cobbles = worn.g;
    let soil = worn.b * (1.0 - cobbles);
    let path = max(worn.r, 0.75 * worn.a) * (1.0 - cobbles) * (1.0 - soil);
    let wild = 1.0 - max(max(cobbles, soil), path);

    let rock = wild * smoothstep(0.35, 0.65, made_of.g + 0.25 * (small - 0.5) + steep * 0.6);
    let forest = wild * made_of.r * (1.0 - rock);
    let gravel = smoothstep(0.55, 0.9, made_of.b + 0.3 * (small - 0.5)) * (wild - rock);
    let open = max(wild - rock - forest - gravel, 0.0);
    let withered = clamp(season.dry * 0.85 + 0.45 * (broad - 0.55), 0.0, 1.0);
    let thin = clamp(1.6 * (small - 0.45) + 0.5 * (broad - 0.5), 0.0, 1.0) * (1.0 - withered);

    var sum: Sum;
    let tint = season.tint;
    lay(&sum, GRASS, at, dx, dy, 2.6, open * (1.0 - withered) * (1.0 - thin), far, tint);
    lay(&sum, SPARSE, at, dx, dy, 3.1, open * thin, far, tint);
    lay(&sum, WITHERED, at, dx, dy, 3.4, open * withered, far, vec3(1.0));
    lay(&sum, FOREST, at, dx, dy, 3.0, forest, far, mix(vec3(1.0), tint, 0.5));
    lay(&sum, GRAVEL, at, dx, dy, 2.8, gravel, far, vec3(1.0));
    lay(&sum, ROCK, at, dx, dy, 9.0, rock, far, vec3(1.0));
    lay(&sum, SOIL, at, dx, dy, 3.0, soil, far, vec3(1.0));
    lay(&sum, PATH, at, dx, dy, 3.2, path, far, vec3(1.0));
    lay(&sum, COBBLES, at, dx, dy, 3.0, cobbles, far, vec3(1.0));
    // Snow fills from the hollows up.
    let snow = smoothstep(0.0, 0.5, season.snow * 1.5 * made_of.a - 0.5 * small);
    lay(&sum, SNOW, at, dx, dy, 4.0, snow * 12.0, far, vec3(1.0));

    var colour = sum.colour / sum.weight;
    let arm = sum.arm / sum.weight;
    // Large, soft differences of light and hue, as in any real meadow.
    colour *= mix(0.78, 1.18, broad) * mix(0.92, 1.08, small);
    let wet = season.wet * (1.0 - snow);
    colour *= 1.0 - 0.35 * wet;

    // Image x runs east and image y south, so relief points up along north.
    let n = normalize(sum.normal / sum.weight * vec3(1.0, 1.0, 1.0 + 2.0 * far));
    let up = normalize(in.world_normal);
    let east = normalize(vec3(1.0, 0.0, 0.0) - up * up.x);
    pbr.N = normalize(east * n.x + cross(up, east) * n.y + up * n.z);

    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = mix(max(arm.g, 0.5), 0.35, wet * 0.6);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion *= arm.r;

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
