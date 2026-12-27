// People: poses a figure by its row, gives it its face, folds away what it does
// not wear and colours the rest. See figures/mod.rs. One vertex shader for the
// picture, the prepass and the shadows, so that all agree.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::utils::interleaved_gradient_noise;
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
    mesh_view_bindings::lights,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    shadows::fetch_directional_shadow,
};

const RIGID = 25u;

struct Row {
    // The rows of each bone's matrix, now and in the last frame.
    now: array<vec4<f32>, 75>,
    before: array<vec4<f32>, 75>,
    // How far hems are swung, now and in the last frame, metres.
    swing: vec4<f32>,
    // What makes the face and closes the hands, four in a word.
    shape: array<u32, 7>,
    // Each a colour's square root and one thing more.
    coat: u32,      // starving
    lower: u32,     // wet
    hat: u32,       // mud
    hair: u32,      // sun
    second: u32,    // weaves of coat and skirt
    linen: u32,     // worn out
    worn: u32,
    skin: u32,
    iris: u32,      // stubble
}

struct Shapes { heads: u32, face: u32, hands: u32, grips: u32, rows: array<u32> }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> shapes: Shapes;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> people: array<Row>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var cloths: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var weaves: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var strands: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var skins: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var reliefs: texture_2d_array<f32>;

// Layers and tints, in the order of scripts/people_body.py.
const LINEN = 0;
const WOOL = 1;
const LEATHER = 2;
const STRAW = 3;
const FUR = 4;
const FABRICS = 6;
const SKIN = 8;
const EYE = 9;
const HAIR_CARD = 10;
const FRINGE = 11;
const COAT = 1;
const LOWER = 2;
const WHITE = 3;
const BOOTS = 4;
const HAIR = 5;
const HAT = 6;
const SECOND = 7;
const IRON = 14;
const WOOD = 15;
// Metres one round of a fabric's picture covers.
const FABRIC_M = array<f32, 6>(0.35, 0.45, 0.5, 0.45, 0.40, 0.16);
// The box in which shapes are told, metres.
const SHAPE_M = 0.13;

fn shape(tag: u32, channel: u32) -> f32 {
    return unpack4x8snorm(people[tag].shape[channel / 4u])[channel % 4u];
}

fn offset(at: u32) -> vec3<f32> {
    return vec3(unpack2x16snorm(shapes.rows[at]), unpack2x16snorm(shapes.rows[at + 1u]).x) * SHAPE_M;
}

fn turn(at: u32) -> vec3<f32> {
    return unpack4x8snorm(shapes.rows[at + 2u]).xyz;
}

// What face and hands of this person move a vertex by: its place, or its normal.
fn shaped(tag: u32, number: u32, right: bool, normal: bool) -> vec3<f32> {
    var sum = vec3(0.0);
    if number == 0u { return sum; }
    var at = (number - 1u) * shapes.face * 3u;
    var channel = 0u;
    var count = shapes.face;
    if number > shapes.heads {
        at = (shapes.heads * shapes.face + (number - 1u - shapes.heads) * shapes.grips) * 3u;
        channel = shapes.face;
        count = 2u;
    }
    for (var i = 0u; i < count; i++) {
        var share = shape(tag, channel + i);
        if number > shapes.heads {
            share = select(shape(tag, shapes.face + select(0u, 1u, right)), shape(tag, shapes.face + 2u), i == 1u);
        }
        if abs(share) < 0.004 { continue; }
        if normal { sum += share * turn(at + i * 3u); } else { sum += share * offset(at + i * 3u); }
    }
    return sum;
}

struct Bone { x: vec4<f32>, y: vec4<f32>, z: vec4<f32> }

fn posed(packed: vec4<f32>, tag: u32, earlier: bool) -> Bone {
    let bones = u32(packed.x);
    let weights = u32(packed.y);
    var left = 1.0;
    var sum = Bone(vec4(0.0), vec4(0.0), vec4(0.0));
    for (var i = 0u; i < 4u; i++) {
        var weight = f32((weights >> (8u * i)) & 255u) / 255.0;
        if i == 3u { weight = left; }
        left -= weight;
        if weight < 0.002 { continue; }
        let row = min((bones >> (6u * i)) & 63u, RIGID - 1u) * 3u;
        if earlier {
            sum.x += weight * people[tag].before[row];
            sum.y += weight * people[tag].before[row + 1u];
            sum.z += weight * people[tag].before[row + 2u];
        } else {
            sum.x += weight * people[tag].now[row];
            sum.y += weight * people[tag].now[row + 1u];
            sum.z += weight * people[tag].now[row + 2u];
        }
    }
    return sum;
}

fn moved(bone: Bone, at: vec4<f32>) -> vec3<f32> {
    return vec3(dot(bone.x, at), dot(bone.y, at), dot(bone.z, at));
}

// Hems lag behind and swing out; what swings out also rises.
fn swung(at: vec3<f32>, rest: vec3<f32>, hang: f32, swing: vec2<f32>) -> vec3<f32> {
    let fold = 1.0 + 0.35 * sin(rest.x * 31.0 + rest.z * 23.0);
    let way = swing * hang * fold;
    return at + vec3(way.x, 0.9 * dot(way, way), way.y);
}

// The most that cloth is moved in under other cloth, metres.
const DEEP_M = 0.08;
// What lies on top is this much nearer to the camera for each layer, metres, so
// that no hem flickers through another.
const LAYER_M = 0.0012;

// A direction told in two times eight bits.
fn direction(told: u32) -> vec3<f32> {
    let p = (vec2(f32(told & 255u), f32(told >> 8u)) - 127.0) / 127.0;
    let z = 1.0 - abs(p.x) - abs(p.y);
    let fold = max(-z, 0.0);
    return normalize(vec3(p - select(vec2(-fold), vec2(fold), p >= vec2(0.0)), z));
}

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let index = in.instance_index;
    let tag = mesh_functions::get_tag(index);
    let what = u32(in.uv_b.x + 0.5);
    let extra = unpack4x8unorm(u32(in.color.z));

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;
    out.uv = in.uv;
    out.uv_b = vec2(f32(what & 255u), extra.z);
    // On to the fragments: whose row, the light in the folds, how high it hangs.
    out.color = vec4(f32(tag), extra.x, in.position.y, 1.0);

    // Vest, coat, apron, neckcloth, shawl, hood, veil.
    let worn = people[tag].worn;
    let over = ((worn >> 1u) & 31u) | (((worn >> 8u) & 1u) << 5u) | (((worn >> 6u) & 1u) << 6u);
    // Left off, or out of sight under something else.
    if ((worn >> ((what >> 8u) & 31u)) & 1u) == 0u || (over & (what >> 17u)) != 0u {
        // All of it in one point.
        out.world_position = vec4(0.0, 0.0, 0.0, 1.0);
        out.position = vec4(0.0, 0.0, 0.0, 1.0);
@if(!PREPASS_PIPELINE)
        out.world_normal = vec3(0.0, 1.0, 0.0);
@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
        out.world_normal = vec3(0.0, 1.0, 0.0);
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
        out.previous_world_position = out.world_position;
        return out;
    }

    let right = in.position.x > 0.0;
    var number = u32(in.color.w + 0.5);
    var rest = in.position;
    if (what & 15u) < SKIN {
        // Drawn in under what is over it, or it would come through.
        let covered = u32(in.uv_b.y + 0.5);
        if (over & covered) != 0u { rest += direction(number) * f32(covered >> 8u) / 255.0 * DEEP_M; }
        number = 0u;
    } else {
        rest += shaped(tag, number, right, false) * in.uv_b.y;
    }
    let world_from_local = mesh_functions::get_world_from_local(index);
    let bone = posed(in.color, tag, false);
    let at = swung(moved(bone, vec4(rest, 1.0)), in.position, extra.y, people[tag].swing.xy);
    out.world_position = world_from_local * vec4(at, 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
    if view.clip_from_view[3][3] == 0.0 {
        // Depth is one over the distance.
        let nearer = f32((what >> 13u) & 15u) * LAYER_M;
        out.position.z *= out.position.w / max(out.position.w - nearer, 0.05);
    }

@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}

@if(!PREPASS_PIPELINE) {
    let n = in.normal + shaped(tag, number, right, true);
    out.world_normal = normalize((world_from_local * vec4(moved(bone, vec4(n, 0.0)), 0.0)).xyz);
}

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
    let n = in.normal + shaped(tag, number, right, true);
    out.world_normal = normalize((world_from_local * vec4(moved(bone, vec4(n, 0.0)), 0.0)).xyz);
}

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    let earlier = posed(in.color, tag, true);
    let was = swung(moved(earlier, vec4(rest, 1.0)), in.position, extra.y, people[tag].swing.zw);
    out.previous_world_position = mesh_functions::get_previous_world_from_local(index) * vec4(was, 1.0);
}

    return out;
}

fn is_hair(layer: i32) -> bool {
    return layer == HAIR_CARD || layer == FRINGE;
}

// Whether we see through the hair here. Each frame asks another threshold of
// each pixel, which antialiasing over time turns into soft strands. The picture
// and its prepass ask the same one.
fn is_gap(alpha: f32, pixel: vec2<f32>) -> bool {
@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
    return alpha < 0.5;
@else
    return alpha < 0.12 + 0.76 * interleaved_gradient_noise(floor(pixel), view.frame_count);
}

fn strand(uv: vec2<f32>, layer: i32) -> vec4<f32> {
    var s = textureSample(strands, repeat, uv, select(0, 1, layer == FRINGE));
    // Averaged over a mipmap strands thin out; far off hair is no thinner.
    let texels = fwidth(uv) * 1024.0;
    s.a = saturate(s.a * (1.0 + 0.22 * max(log2(max(max(texels.x, texels.y), 1.0)), 0.0)));
    return s;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let layer = i32(in.uv_b.x + 0.5) & 15;
    let alpha = strand(in.uv, layer).a;
    if is_hair(layer) && is_gap(alpha, in.position.xy) { discard; }
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * select(-0.5, 0.5, is_front || is_hair(layer)) + 0.5, 1.0);
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    let layer = i32(in.uv_b.x + 0.5) & 15;
    let alpha = strand(in.uv, layer).a;
    if is_hair(layer) && is_gap(alpha, in.position.xy) { discard; }
}

// Freckles: spots of a millimetre or two, `share` of the places that could have one.
@if(!PREPASS_PIPELINE)
fn freckled(at: vec2<f32>, share: f32) -> f32 {
    let i = floor(at);
    let own = hashed(i + 17.0);
    let mid = 0.5 + 0.5 * (vec2(hashed(i), hashed(i + 5.0)) - 0.5);
    let r = 0.16 + 0.22 * hashed(i + 11.0);
    let soft = max(fwidth(at.x) + fwidth(at.y), 0.12);
    let spot = 1.0 - smoothstep(r - soft * 0.5, r + soft, length(fract(at) - mid));
    return spot * step(own, share) * saturate(1.6 - soft);
}

@if(!PREPASS_PIPELINE)
fn dye(packed: u32) -> vec3<f32> {
    let root = unpack4x8unorm(packed).rgb;
    return root * root;
}

@if(!PREPASS_PIPELINE)
fn extra(packed: u32) -> f32 {
    return unpack4x8unorm(packed).a;
}

@if(!PREPASS_PIPELINE)
fn hashed(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

@if(!PREPASS_PIPELINE)
fn cloudy(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hashed(i), hashed(i + vec2(1.0, 0.0)), u.x),
        mix(hashed(i + vec2(0.0, 1.0)), hashed(i + vec2(1.0, 1.0)), u.x), u.y);
}

// Stripes and checks as they are woven: 1 fine stripes, 2 broad ones, 3 a check,
// 4 a check of two sizes. Returns light and dark about 1.
@if(!PREPASS_PIPELINE)
fn woven(kind: u32, metres: vec2<f32>) -> f32 {
    if kind == 0u { return 1.0; }
    let every = array<f32, 5>(1.0, 0.022, 0.060, 0.044, 0.070)[min(kind, 4u)];
    let p = metres / every;
    let soft = max(fwidth(p), vec2(0.04));
    let band = smoothstep(vec2(0.30) - soft, vec2(0.30) + soft, abs(fract(p) - 0.5));
    let clear = saturate(1.0 - max(soft.x, soft.y) * 1.2);
    let mean = 0.8;
    var v = mix(0.62, 1.10, band.x);
    if kind >= 3u { v = mix(0.58, 1.12, 0.5 * (band.x + band.y)); }
    return mix(mean + 0.12, v, clear);
}

// A map of small slopes laid on a surface the way its uv run.
@if(!PREPASS_PIPELINE)
fn bumped(N: vec3<f32>, world: vec3<f32>, uv: vec2<f32>, n: vec3<f32>) -> vec3<f32> {
    let px = dpdx(world);
    let py = dpdy(world);
    let ux = dpdx(uv);
    let uy = dpdy(uv);
    let a = cross(py, N);
    let b = cross(N, px);
    let T = a * ux.x + b * uy.x;
    let B = a * ux.y + b * uy.y;
    let size = inverseSqrt(max(max(dot(T, T), dot(B, B)), 1.0e-20));
    return normalize(T * size * n.x + B * size * n.y + N * n.z);
}

// How creased cloth lies here, 0 to 1: long soft ridges, and short ones where
// a limb bends.
fn creased(at: vec2<f32>, bend: f32) -> f32 {
    let long = 1.0 - abs(2.0 * cloudy(at * vec2(13.0, 5.0) + 0.6 * sin(at.yx * 11.0)) - 1.0);
    let short = 1.0 - abs(2.0 * cloudy(at.yx * vec2(38.0, 13.0)) - 1.0);
    return long * long * 0.75 + short * short * (0.10 + 0.45 * bend);
}

// A surface raised by `high` metres, which its neighbours tell by their difference.
@if(!PREPASS_PIPELINE)
fn raised(N: vec3<f32>, world: vec3<f32>, high: f32) -> vec3<f32> {
    let px = dpdx(world);
    let py = dpdy(world);
    let a = cross(py, N);
    let b = cross(N, px);
    let det = dot(px, a);
    let slope = sign(det) * (a * dpdx(high) + b * dpdy(high));
    return normalize(max(abs(det), 1.0e-12) * N - slope);
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let what = i32(in.uv_b.x + 0.5);
    let layer = what & 15;
    let tint = what >> 4u;
    let tag = u32(in.color.x + 0.5);
    let shade = in.color.y;
    let high = in.color.z;
    let rub = in.uv_b.y;
    let uv = in.uv;
    let bias = view.mip_bias;

    // Everything is looked up before any branch, as derivatives ask for it.
    let page = min(layer, FABRICS - 1);
    let scan = textureSampleBias(cloths, repeat, uv, page, bias).rgb;
    let thread = textureSampleBias(weaves, repeat, uv, page, bias).xyz * 2.0 - 1.0;
    let lock = strand(uv, layer);
    if is_hair(layer) && is_gap(lock.a, in.position.xy) { discard; }
    let pages = unpack4x8unorm(people[tag].skin);
    let first = i32(pages.x * 255.0 + 0.5);
    let second = i32(pages.y * 255.0 + 0.5);
    let flesh = mix(textureSampleBias(skins, repeat, uv, first, bias).rgb,
        textureSampleBias(skins, repeat, uv, second, bias).rgb, pages.z);
    let relief = mix(textureSampleBias(reliefs, repeat, uv, first, bias),
        textureSampleBias(reliefs, repeat, uv, second, bias), pages.z);
    let metres = uv * FABRIC_M[page];
    let weave = u32(extra(people[tag].second) * 255.0 + 0.5);
    let pattern = woven(select(select(0u, weave >> 4u, tint == LOWER), weave & 15u, tint == COAT), metres);
    let blotch = cloudy(metres * 9.0 + f32(tag)) * 0.6 + cloudy(metres * 41.0) * 0.4;

    let crease = creased(metres + f32(tag & 63u), rub);
    // Too small to be seen from afar, where it would only flicker.
    let fine = saturate(1.4 - 60.0 * max(fwidth(metres.x), fwidth(metres.y)));

    let wet = extra(people[tag].lower);
    let mud = extra(people[tag].hat);
    let hair = dye(people[tag].hair);
    let old = extra(people[tag].linen);
    let N = normalize(pbr.world_normal);
    var normal = N;
    var colour = vec3(0.6);
    var rough = 0.95;
    var shine = 0.2;
    // How much light goes in on one side of an edge and comes out on the other.
    var lets_through = vec3(0.0);
    var combed = vec3(0.0);

    if layer < FABRICS {
        // Stored grey; this is the grey that stands for 1.
        colour = scan / 0.305;
        if tint == COAT { colour *= dye(people[tag].coat) * pattern; }
        else if tint == LOWER { colour *= dye(people[tag].lower) * pattern; }
        else if tint == WHITE { colour *= dye(people[tag].linen); }
        else if tint == HAT { colour *= dye(people[tag].hat); }
        else if tint == SECOND { colour *= dye(people[tag].second); }
        else if tint == HAIR { colour *= hair; }
        else if tint == BOOTS { colour *= vec3(0.082, 0.050, 0.031); rough = 0.58; shine = 0.4; }
        else if tint == WOOD { colour *= vec3(0.23, 0.15, 0.085); rough = 0.75; }
        else if tint == IRON { colour = vec3(0.09, 0.085, 0.08); rough = 0.5; shine = 0.7; }
        else { colour *= 0.305 * select(vec3(1.0), vec3(1.35, 1.08, 0.66), layer == STRAW); }
        if tint < IRON {
            // Washed out where it rubs, darker where hands and years were.
            let grey = vec3(dot(colour, vec3(0.2126, 0.7152, 0.0722)));
            let thin = saturate(rub * (0.35 + old) * (0.6 + 0.8 * blotch));
            colour = mix(colour, mix(grey, vec3(0.32, 0.29, 0.24), 0.35) * 1.35, 0.55 * thin);
            colour *= 1.0 - 0.20 * old * smoothstep(0.45, 0.8, blotch);
            // Patched where it wore through.
            let patched = select(0.0, 1.0, old > 0.55 && layer == WOOL && tint != HAT);
            let inside = smoothstep(0.60, 0.62, rub);
            let seam = smoothstep(0.55, 0.57, rub) * (1.0 - smoothstep(0.62, 0.65, rub));
            colour *= mix(1.0, mix(1.0, 0.72 + 0.5 * hashed(vec2(f32(tag), 3.0)), inside) * (1.0 - 0.45 * seam), patched);
            // Dust and mud from the way, up from the hem.
            let splash = saturate((0.10 + 0.42 * mud - high) / 0.22 + (blotch - 0.5) * 1.3);
            colour = mix(colour, vec3(0.115, 0.083, 0.055) * (0.7 + 0.6 * blotch), splash * (0.35 + 0.55 * mud));
            // Rain goes in from above.
            let soaked = wet * smoothstep(-0.3, 0.7, N.y + 0.6 * blotch + 0.3 * wet);
            colour *= mix(vec3(1.0), vec3(0.46, 0.45, 0.45), soaked * select(1.0, 0.35, layer == LEATHER));
            rough = mix(rough, 0.55, soaked * 0.8);
            shine = mix(shine, 0.4, soaked);
        }
        if layer == LINEN || layer == STRAW { lets_through = colour * 0.16; }
        if tint < WOOD && tint != IRON {
            let stiff = array<f32, 6>(0.0040, 0.0030, 0.0018, 0.0, 0.0, 0.0)[layer];
            normal = raised(N, in.world_position.xyz, crease * stiff * fine);
            colour *= mix(1.0, 0.72 + 0.42 * crease, fine * 0.7 * step(0.0001, stiff));
        }
        if tint != IRON { normal = bumped(normal, in.world_position.xyz, uv, thread * vec3(1.35, 1.35, 1.0)); }
    } else if layer == SKIN {
        colour = flesh;
        let pale = extra(people[tag].coat);
        let sun = extra(people[tag].hair);
        let grey = dot(colour, vec3(0.2126, 0.7152, 0.0722));
        colour = mix(colour, vec3(grey) * vec3(1.12, 1.08, 0.98), 0.45 * pale);
        // The scans are of people from studios; these work in the open.
        colour *= mix(vec3(0.89, 0.76, 0.66), vec3(0.76, 0.59, 0.47), sun) * (pages.w * 255.0 / 127.0);
        // Uneven, as skin is, and red where wind and sun get at it first.
        let seed = f32((people[tag].worn >> 21u) & 127u);
        let ruddy = 0.45 + 0.55 * hashed(vec2(seed, 7.0));
        colour *= 1.0 + 0.10 * (cloudy(uv * vec2(42.0, 84.0) + seed) - 0.5) + 0.05 * (cloudy(uv * vec2(130.0, 260.0)) - 0.5);
        let red = saturate(rub * (0.7 + 0.6 * cloudy(uv * vec2(60.0, 120.0) + seed)));
        colour *= mix(vec3(1.0), vec3(1.06, 0.66, 0.60), red * ruddy * (1.0 - 0.8 * pale) * 0.8);
        let speckled = saturate(hashed(vec2(seed, 3.0)) * 2.2 - 1.2) * smoothstep(0.10, 0.22, grey);
        let spots = max(freckled(uv * vec2(270.0, 540.0), 0.5), freckled(uv * vec2(160.0, 320.0) + 9.0, 0.35));
        colour *= mix(vec3(1.0), vec3(0.66, 0.50, 0.40), spots * speckled * (0.25 + 0.75 * rub) * step(0.5, high));
        // Roots under the hair, and what the razor left.
        let crown = f32(people[tag].worn >> 28u) / 15.0;
        colour = mix(colour, hair * 0.6, 0.80 * relief.b * crown);
        let stubble = extra(people[tag].iris);
        // A beard hides the skin between its hairs; a shaven chin does not.
        let bearded = step(0.99, stubble);
        let bristles = mix(mix(hair, vec3(0.05), 0.4) + colour * 0.35, hair * 0.70, bearded);
        colour = mix(colour, bristles, mix(0.42, 0.94, bearded) * saturate(relief.a * mix(1.0, 1.3, bearded)) * stubble);
        let n = relief.xy * 2.0 - 1.0;
        normal = bumped(N, in.world_position.xyz, uv, vec3(n, sqrt(max(1.0 - dot(n, n), 0.05))));
        rough = mix(0.50 + 0.10 * (1.0 - shade), 0.30, wet);
        shine = 0.38;
        lets_through = colour * vec3(0.55, 0.20, 0.10);
    } else if layer == EYE {
        // uv is the place on the ball in radii from the middle of the iris.
        let r = length(uv);
        let iris = dye(people[tag].iris);
        let turn = atan2(uv.y, uv.x);
        let rays = 0.75 + 0.5 * cloudy(vec2(turn * 9.0, r * 7.0));
        let ring = smoothstep(0.17, 0.21, r);
        var inner = iris * rays * mix(1.5, 0.8, smoothstep(0.2, 0.46, r));
        inner = mix(vec3(0.004), inner, ring);
        let white = mix(vec3(0.62, 0.57, 0.52), vec3(0.50, 0.30, 0.25), 0.55 * smoothstep(0.55, 1.0, abs(uv.x)));
        colour = mix(inner, white, smoothstep(0.455, 0.515, r));
        colour *= mix(0.62, 1.0, smoothstep(0.42, 0.52, abs(r - 0.49) + 0.42));
        // The upper lid and its lashes throw their shadow.
        colour *= mix(0.30, 1.0, smoothstep(0.55, 0.02, uv.y)) * shade;
        rough = 0.06;
        shine = 0.45;
    } else if is_hair(layer) {
        let own = 0.80 + 0.40 * lock.g;
        colour = select(dye(people[tag].linen) * 0.1, hair, tint == HAIR);
        if layer == FRINGE && tint != HAIR { colour = mix(hair, vec3(0.02, 0.014, 0.01), 0.75); }
        colour *= own * lock.r * mix(0.62, 1.10, lock.b);
        rough = mix(0.62, 0.42, wet);
        shine = 0.22;
        colour *= mix(1.0, 0.55, wet);
        lets_through = colour * 0.28;
        // Strands run along v.
        let px = dpdx(in.world_position.xyz);
        let py = dpdy(in.world_position.xyz);
        let v = vec2(dpdx(uv.y), dpdy(uv.y));
        combed = cross(py, N) * v.x + cross(N, px) * v.y;
        combed *= inverseSqrt(max(dot(combed, combed), 1.0e-20));
    } else {
        colour = vec3(0.55, 0.50, 0.42);
        rough = 0.35;
    }

    pbr.N = normal;
    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = rough;
    pbr.material.reflectance = vec3(shine);
    pbr.material.metallic = 0.0;
    // The baked shade and the one found on the screen are of the same folds: the darker counts, once.
    pbr.diffuse_occlusion = min(pbr.diffuse_occlusion, vec3(mix(0.35, 1.0, shade)));
    pbr.specular_occlusion = min(pbr.specular_occlusion, mix(0.15, 1.0, shade));

    var lit = apply_pbr_lighting(pbr);
    // The sun again: through ears, nostrils, linen and hair, softly round every
    // edge of a face, and along the strands. One look-up, no pass of its own.
    if lights.n_directional_lights > 0u && (lets_through.r > 0.0) {
        let sun = lights.directional_lights[0].direction_to_light;
        let facing = dot(normal, sun);
        let soft = saturate((facing + 0.5) / 1.5);
        let more = max(soft * soft - saturate(facing), 0.0);
        let along = dot(combed, normalize(sun + pbr.V));
        let gloss = select(0.0, pow(max(1.0 - along * along, 0.0), 40.0) * 0.16 * saturate(facing + 0.4), layer == HAIR_CARD);
        if more + gloss > 0.002 {
            let z = dot(vec4(view.view_from_world[0].z, view.view_from_world[1].z, view.view_from_world[2].z,
                view.view_from_world[3].z), in.world_position);
            // From a little nearer the light, or all beyond the edge is in its own shadow.
            let start = in.world_position + vec4(sun * 0.03, 0.0);
            let open = fetch_directional_shadow(0u, start, N, z, in.position.xy);
            let light = lights.directional_lights[0].color.rgb * view.exposure * open * mix(0.3, 1.0, shade);
            lit = vec4(lit.rgb + light * (lets_through * more * 0.55 + mix(hair, vec3(1.0), 0.35) * gloss * 0.12), lit.a);
        }
    }

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, lit);
    return out;
}
