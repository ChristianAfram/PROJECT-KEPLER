// People: poses a figure by its row and dresses it. See figures/mod.rs. One
// vertex shader for the picture, the prepass and the shadows, so that all agree.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput};

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions::calculate_motion_vector;

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Moment { clip: u32, phase: f32, other: u32, other_phase: f32, share: f32 }

struct Row {
    now: Moment,
    before: Moment,
    body: u32,
    coat: u32,
    lower: u32,
    hat: u32,
    hair: u32,
    spare: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> motions: array<vec2<u32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> people: array<Row>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var normals: texture_2d_array<f32>;

const CLIPS = 10u;
const FRAMES = 32u;
const BONES = 23u;

// Layers and tints, in the order of scripts/people.py.
const LEATHER = 2;
const FABRICS = 4;
const FIRST_SKIN = 11;
const COAT = 1;
const LOWER = 2;
const WHITE = 3;
const BOOTS = 4;
const HAIR = 5;
const HAT = 6;
const IRON = 254;
const WOOD = 255;

// Rows of a bone's matrix.
struct Bone { x: vec4<f32>, y: vec4<f32>, z: vec4<f32> }

fn motion_row(i: u32) -> vec4<f32> {
    let half = motions[i];
    return vec4(unpack2x16float(half.x), unpack2x16float(half.y));
}

fn add_bone(sum: Bone, body: u32, clip: u32, phase: f32, bone: u32, weight: f32) -> Bone {
    let at = fract(phase) * f32(FRAMES);
    let first = u32(at) % FRAMES;
    let part = fract(at);
    let clip_start = (body * CLIPS + clip) * FRAMES;
    let a = ((clip_start + first) * BONES + bone) * 3u;
    let b = ((clip_start + (first + 1u) % FRAMES) * BONES + bone) * 3u;
    return Bone(
        sum.x + weight * mix(motion_row(a), motion_row(b), part),
        sum.y + weight * mix(motion_row(a + 1u), motion_row(b + 1u), part),
        sum.z + weight * mix(motion_row(a + 2u), motion_row(b + 2u), part),
    );
}

fn posed(packed: vec4<f32>, body: u32, moment: Moment) -> Bone {
    let bones = u32(packed.x);
    let weights = u32(packed.y);
    var left = 1.0;
    var sum = Bone(vec4(0.0), vec4(0.0), vec4(0.0));
    for (var i = 0u; i < 4u; i++) {
        var weight = f32((weights >> (8u * i)) & 255u) / 255.0;
        if i == 3u { weight = left; }
        left -= weight;
        if weight < 0.002 { continue; }
        let bone = (bones >> (5u * i)) & 31u;
        sum = add_bone(sum, body, moment.clip, moment.phase, bone, weight * moment.share);
        if moment.share < 1.0 {
            sum = add_bone(sum, body, moment.other, moment.other_phase, bone, weight * (1.0 - moment.share));
        }
    }
    return sum;
}

fn moved(bone: Bone, at: vec4<f32>) -> vec3<f32> {
    return vec3(dot(bone.x, at), dot(bone.y, at), dot(bone.z, at));
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let index = in.instance_index;
    let tag = mesh_functions::get_tag(index);
    let person = people[tag];
    let world_from_local = mesh_functions::get_world_from_local(index);
    let bone = posed(in.color, person.body, person.now);
    out.world_position = world_from_local * vec4(moved(bone, vec4(in.position, 1.0)), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    out.uv = in.uv;
    out.uv_b = in.uv_b;
    // On to the fragments: whose row, and the shading in the folds.
    out.color = vec4(f32(tag), 0.0, in.color.z, 1.0);

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(!PREPASS_PIPELINE)
    out.world_normal = normalize((world_from_local * vec4(moved(bone, vec4(in.normal, 0.0)), 0.0)).xyz);

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normalize((world_from_local * vec4(moved(bone, vec4(in.normal, 0.0)), 0.0)).xyz);

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let earlier = posed(in.color, person.body, person.before);
    out.previous_world_position = mesh_functions::get_previous_world_from_local(index)
        * vec4(moved(earlier, vec4(in.position, 1.0)), 1.0);
}

    return out;
}

// Whether hair lets us see through it here; cloth and skin never do.
fn is_gap(uv: vec2<f32>, layer: i32) -> bool {
    let alpha = textureSample(colours, repeat, uv, layer).a;
    return layer >= FABRICS && layer < FIRST_SKIN && alpha < 0.45;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    if is_gap(in.uv, i32(in.uv_b.x + 0.5)) { discard; }
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * select(-0.5, 0.5, is_front) + 0.5, 1.0);
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    if is_gap(in.uv, i32(in.uv_b.x + 0.5)) { discard; }
}

@if(!PREPASS_PIPELINE)
fn dye(packed: u32) -> vec3<f32> {
    let root = unpack4x8unorm(packed).rgb;
    return root * root;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let layer = i32(in.uv_b.x + 0.5);
    let tint = i32(in.uv_b.y + 0.5);
    let person = people[u32(in.color.x + 0.5)];
    let scan = textureSampleBias(colours, repeat, in.uv, layer, view.mip_bias);
    if layer >= FABRICS && layer < FIRST_SKIN && scan.a < 0.45 { discard; }

    // Cloth and hair are stored grey; these are the greys that stand for 1.
    var colour = scan.rgb;
    var rough = 0.95;
    var shine = 0.2;
    if tint == COAT { colour = dye(person.coat) * scan.rgb / 0.305; }
    else if tint == LOWER { colour = dye(person.lower) * scan.rgb / 0.305; }
    else if tint == WHITE { colour = vec3(0.62, 0.58, 0.50) * scan.rgb / 0.305; }
    else if tint == HAT { colour = dye(person.hat) * scan.rgb / 0.305; }
    else if tint == BOOTS { colour = vec3(0.075, 0.045, 0.028) * scan.rgb / 0.305; rough = 0.62; shine = 0.4; }
    else if tint == HAIR { colour = dye(person.hair) * scan.rgb / 0.242; rough = 0.6; shine = 0.35; }
    else if tint == WOOD { colour = vec3(0.23, 0.15, 0.085) * scan.rgb / 0.305; rough = 0.75; }
    else if tint == IRON { colour = vec3(0.09, 0.085, 0.08); rough = 0.5; shine = 0.7; }
    else if layer >= FIRST_SKIN {
        let pale = unpack4x8unorm(person.coat).a;
        let grey = dot(colour, vec3(0.2126, 0.7152, 0.0722));
        colour = mix(colour, vec3(grey) * vec3(1.12, 1.08, 0.98), 0.65 * pale);
        // Weathered: these are scans of people from studios.
        colour *= vec3(0.86, 0.79, 0.72);
        rough = 0.52;
        shine = 0.35;
    }
    colour *= mix(0.45, 1.0, in.color.z);

    let N = normalize(pbr.world_normal);
    pbr.N = N;
    if layer < FABRICS && tint != IRON {
        // The weave, turned the way uv runs over the cloth.
        let n = textureSampleBias(normals, repeat, in.uv, layer, view.mip_bias).xyz * 2.0 - 1.0;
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
    }
    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = rough;
    pbr.material.reflectance = vec3(shine);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion *= mix(0.6, 1.0, in.color.z);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
