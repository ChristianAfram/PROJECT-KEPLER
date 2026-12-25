// Poses an animal by its row and paints it. See ../animals.rs. One vertex shader
// for the picture, the prepass and the shadows, so that all agree.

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

// As in model.rs and animals.rs.
struct Stance {
    pivots: array<vec4<f32>, 12>,
    // How far it sinks to lie, how far neck and head bend to graze, 1 for a bird.
    bends: vec4<f32>,
}

struct Beast {
    // Coat, and how woolly it is.
    coat: vec4<f32>,
    // Bare skin, and how much of the coat is patched.
    skin: vec4<f32>,
    // Patches, and the seed of their shapes.
    patches: vec4<f32>,
    // Gait in radians, how much it walks, grazes and lies.
    gait: vec4<f32>,
    // Head turned, wings beating, sim minutes.
    more: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> stance: Stance;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> beasts: array<Beast>;

const NECK = 1;
const HEAD = 2;
const UPPER = 3;
const LOWER = 7;
const TAIL = 11;

const COAT = 0;
const SKIN = 1;
const HORN = 2;
const DARK = 3;
const EYE = 4;
const PALE = 5;
const RED = 6;
const FLEECE = 7;
const BEAK = 8;

const TAU = 6.2831853;

struct Point { at: vec3<f32>, normal: vec3<f32> }

fn about_x(v: vec3<f32>, a: f32) -> vec3<f32> {
    return vec3(v.x, v.y * cos(a) - v.z * sin(a), v.y * sin(a) + v.z * cos(a));
}

fn about_y(v: vec3<f32>, a: f32) -> vec3<f32> {
    return vec3(v.x * cos(a) + v.z * sin(a), v.y, v.z * cos(a) - v.x * sin(a));
}

fn about_z(v: vec3<f32>, a: f32) -> vec3<f32> {
    return vec3(v.x * cos(a) - v.y * sin(a), v.x * sin(a) + v.y * cos(a), v.z);
}

fn nod(p: Point, joint: i32, a: f32) -> Point {
    let pivot = stance.pivots[joint].xyz;
    return Point(pivot + about_x(p.at - pivot, a), about_x(p.normal, a));
}

fn swing(p: Point, joint: i32, a: f32) -> Point {
    let pivot = stance.pivots[joint].xyz;
    return Point(pivot + about_y(p.at - pivot, a), about_y(p.normal, a));
}

fn roll(p: Point, joint: i32, a: f32) -> Point {
    let pivot = stance.pivots[joint].xyz;
    return Point(pivot + about_z(p.at - pivot, a), about_z(p.normal, a));
}

// Where a point of the standing animal is in this pose, for one bone.
fn carried(start: Point, bone: i32, beast: Beast) -> Point {
    var p = start;
    let step = beast.gait.x;
    let walk = beast.gait.y;
    let graze = beast.gait.z;
    let lie = beast.gait.w;
    let look = beast.more.x;
    let time = beast.more.z;
    if stance.bends.w > 0.5 {
        // A bird: shoulder and wrist.
        let beat = beast.more.y * sin(step) * 0.75 + 0.12;
        let bend = beast.more.y * sin(step - 1.1) * 0.55 - 0.08;
        if bone >= LOWER && bone < LOWER + 2 {
            let side = select(1.0, -1.0, bone == LOWER);
            p = roll(p, bone, side * bend);
            p = roll(p, bone - 4, side * beat);
        } else if bone >= UPPER && bone < UPPER + 2 {
            p = roll(p, bone, select(1.0, -1.0, bone == UPPER) * beat);
        }
        return p;
    }
    if bone >= UPPER && bone < TAIL {
        let lower = bone >= LOWER;
        let leg = select(bone - UPPER, bone - LOWER, lower);
        let hind = leg >= 2;
        var shift = array<f32, 4>(0.0, 0.5, 0.75, 0.25);
        let phase = step + shift[leg] * TAU;
        if lower {
            let lifted = max(-cos(phase), 0.0) * select(0.85, -0.75, hind);
            p = nod(p, bone, walk * lifted + lie * select(2.75, -2.45, hind));
        }
        let hip = UPPER + leg;
        p = nod(p, hip, walk * 0.36 * sin(phase) + lie * select(-1.45, 1.3, hind));
    } else if bone == NECK || bone == HEAD {
        let chew = sin(time * 9.0) * 0.05 * graze;
        if bone == HEAD {
            p = nod(p, HEAD, graze * stance.bends.z + chew);
        }
        p = nod(p, NECK, graze * stance.bends.y + walk * 0.05 * sin(step * 2.0) - 0.04 * lie);
        p = swing(p, NECK, look * (1.0 - 0.7 * graze) * (1.0 - 0.5 * walk));
    } else if bone == TAIL {
        p = swing(p, TAIL, 0.3 * sin(time * 2.3) * smoothstep(0.6, 1.0, sin(time * 0.7)) * (1.0 - lie));
    }
    return p;
}

fn posed(rest: Point, packed: vec4<f32>, beast: Beast) -> Point {
    let first = i32(packed.x + 0.5);
    let second = i32(packed.y + 0.5);
    var p = carried(rest, first, beast);
    if packed.z > 0.002 && second != first {
        let q = carried(rest, second, beast);
        p = Point(mix(p.at, q.at, packed.z), mix(p.normal, q.normal, packed.z));
    }
    let lie = beast.gait.w;
    p.at.y -= stance.bends.x * lie;
    // What would be under the ground lies on it.
    if stance.bends.w < 0.5 && lie > 0.01 {
        p.at.y = max(p.at.y, 0.012);
    }
    return p;
}

fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash3(i + vec3(0.0, 1.0, 0.0)), hash3(i + vec3(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash3(i + vec3(0.0, 0.0, 1.0)), hash3(i + vec3(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash3(i + vec3(0.0, 1.0, 1.0)), hash3(i + vec3(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn noise2(p: vec2<f32>) -> f32 {
    return noise3(vec3(p, 0.5));
}

// The colour of a covering on this animal and how it takes the light: 1 fleece,
// 0.5 fur, 0.15 bare, below 0 wet and shining.
// Darker along the back and down the legs, paler below and about the tail, with
// uneven soft borders.
fn toned(fur: vec3<f32>, at: vec3<f32>, up: f32, beast: Beast) -> vec3<f32> {
    let seed = beast.patches.w;
    let ragged = noise3(at * 11.0 + seed) - 0.5 + 0.5 * (noise3(at * 29.0 + seed) - 0.5);
    let knee = stance.pivots[LOWER].y;
    let shoulder = stance.pivots[UPPER].y;
    var out = fur * (0.82 + 0.36 * noise3(at * 4.5 + seed));
    let back = smoothstep(0.35, 0.95, up + 0.7 * ragged);
    out *= 1.0 - 0.38 * back;
    let legs = 1.0 - smoothstep(knee, shoulder, at.y + 0.3 * ragged);
    out *= 1.0 - 0.45 * legs;
    let pale = mix(fur, vec3(0.42, 0.36, 0.27), 0.65);
    let belly = smoothstep(0.15, 0.75, -up + 0.6 * ragged) * (1.0 - legs);
    out = mix(out, pale, 0.7 * belly);
    let tail = stance.pivots[TAIL];
    let from_tail = length((at - vec3(0.0, tail.y - 0.09, tail.z + 0.02)) * vec3(0.9, 1.0, 1.3));
    let rump = 1.0 - smoothstep(0.08, 0.27, from_tail + 0.16 * ragged);
    return mix(out, pale * 1.25, rump * beast.more.w);
}

fn covering(zone: i32, at: vec3<f32>, up: f32, beast: Beast) -> vec4<f32> {
    let coat = beast.coat.rgb;
    let skin = beast.skin.rgb;
    var fur = coat;
    let patched = beast.skin.w;
    if patched > 0.0 {
        let q = at * 3.2 + beast.patches.w;
        let n = noise3(q) * 0.7 + noise3(q * 2.3) * 0.3;
        fur = mix(fur, beast.patches.rgb, smoothstep(-0.03, 0.03, n - (1.0 - patched)));
    }
    switch zone {
        case 1: { return vec4(skin, 0.15); }
        case 2: { return vec4(vec3(0.30, 0.22, 0.13) * (0.6 + 0.4 * beast.coat.r), 0.1); }
        case 3: { return vec4(0.025, 0.018, 0.014, 0.1); }
        case 4: { return vec4(0.006, 0.004, 0.003, -1.0); }
        case 5: { return vec4(mix(coat, vec3(0.55, 0.46, 0.33), 0.75), 0.4); }
        case 6: { return vec4(0.30, 0.012, 0.008, 0.15); }
        // A sheep's fleece, or the darker wool of a camel's hump.
        case 7: { return vec4(fur * mix(0.42, 1.0, step(0.9, beast.coat.w)), 0.5 + 0.5 * beast.coat.w); }
        case 8: { return vec4(0.45, 0.24, 0.03, 0.1); }
        default: { return vec4(toned(fur, at, up, beast), 0.5); }
    }
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let index = in.instance_index;
    let beast = beasts[mesh_functions::get_tag(index)];
    let world_from_local = mesh_functions::get_world_from_local(index);
    var normal = vec3(0.0, 1.0, 0.0);
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    normal = in.normal;
    let now = posed(Point(in.position, normal), in.color, beast);
    out.world_position = world_from_local * vec4(now.at, 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    // Where it was modelled, seen a little from the side, for the grain to stick
    // to the body. The colour, and in the last share how it takes the light.
@if(!PREPASS_PIPELINE)
    out.uv = in.position.zy + in.position.x * 0.7;
@if(!PREPASS_PIPELINE)
    out.color = covering(i32(in.color.w + 0.5), in.position, in.normal.y, beast) * vec4(vec3(mix(0.55, 1.0, in.uv.x)), 1.0);

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normalize((world_from_local * vec4(now.normal, 0.0)).xyz);

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = mesh_functions::get_previous_world_from_local(index)
        * vec4(now.at, 1.0);

    return out;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let rest = in.uv;
    let surface = in.color.w;
    let woolly = smoothstep(0.55, 0.95, surface);
    // Curls of wool, or hairs drawn out along the back.
    let curl = rest * 32.0;
    let hair = rest * vec2(16.0, 62.0);
    let pixel = length(fwidth(rest));
    let curls = 1.0 - smoothstep(0.25, 0.9, pixel * 32.0);
    let hairs = 1.0 - smoothstep(0.4, 1.4, pixel * 55.0);
    let lump = mix(0.5, noise2(curl) * 0.65 + noise2(curl * 2.2) * 0.35, curls);
    let strand = mix(0.5, noise2(hair) * 0.65 + noise2(hair * 2.1 + 7.0) * 0.35, hairs);
    let mottle = noise2(rest * 7.0);
    var colour = in.color.rgb;
    let fur = smoothstep(0.25, 0.45, surface) * (1.0 - woolly);
    colour *= mix(1.0, 0.62 + 0.76 * lump, woolly);
    colour *= mix(1.0, 0.5 + 1.0 * strand, fur);
    colour *= 0.86 + 0.28 * mottle * step(0.0, surface);

    // The curls stand up out of the surface.
    let N = normalize(pbr.world_normal);
    let height = woolly * (lump - 0.5) * 0.024 + fur * (strand - 0.5) * 0.009;
    let px = dpdx(in.world_position.xyz);
    let py = dpdy(in.world_position.xyz);
    let across = cross(py, N);
    let along = cross(N, px);
    let det = dot(px, across);
    let slope = sign(det) * (dpdx(height) * across + dpdy(height) * along);
    pbr.N = normalize(abs(det) * N - slope + 1.0e-12 * N);

    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = select(mix(0.86 + 0.13 * strand, 0.97, woolly), 0.12, surface < -0.5);
    pbr.material.reflectance = vec3(select(0.08, 0.6, surface < -0.5));
    pbr.material.metallic = 0.0;

    var out: FragmentOutput;
    var lit = apply_pbr_lighting(pbr);
    // A fleece and a coat catch the light round their rim.
    let rim = pow(1.0 - max(dot(pbr.N, pbr.V), 0.0), 3.0);
    lit = vec4(lit.rgb * (1.0 + rim * (0.08 + 0.7 * woolly)), lit.a);
    out.color = main_pass_post_lighting_processing(pbr, lit);
    return out;
}
