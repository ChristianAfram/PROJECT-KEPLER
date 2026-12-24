// Grass and its company (see grass.rs): plants sink away with distance, stand
// as high as the season lets them, bend in the wind and take the colour of the
// ground they grow from. One vertex shader for the picture and the prepass, so
// that both move alike.

import bevy_pbr::render::mesh_bindings::mesh;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput};

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    mesh_view_bindings::lights,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct Look {
    tint: vec3<f32>,
    dry: f32,
    snow: f32,
    wet: f32,
    vigour: f32,
    bloom: f32,
    stems: f32,
    wind: f32,
    time: f32,
    before: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var ground: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var clamped: sampler;

// Kinds, as in grass/patch.rs.
const GRASS: i32 = 0;
const FLOWER: i32 = 1;
const STALK: i32 = 2;
const WEED: i32 = 3;
const FERN: i32 = 4;

const WIND_TOWARDS = vec2<f32>(0.8, 0.6);
const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

// The same noise as the ground's, so that their patches agree.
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

fn scan(at: vec2<f32>, layer: i32, metres: f32) -> vec3<f32> {
    return textureSampleLevel(ground, repeat, at / metres, layer, 6.0).rgb;
}

// The colour of the ground at a root, blended as in scans/land.wesl.
fn ground_colour(at: vec2<f32>) -> vec3<f32> {
    let broad = noise(at / 610.0) * 0.6 + noise(at / 173.0) * 0.4;
    let small = noise(at / 37.0) * 0.6 + noise(at / 9.0) * 0.4;
    let withered = clamp(look.dry * 0.85 + 0.45 * (broad - 0.55), 0.0, 1.0);
    let thin = clamp(1.6 * (small - 0.45) + 0.5 * (broad - 0.5), 0.0, 1.0) * (1.0 - withered);
    let green = mix(scan(at, 0, 2.6), scan(at, 1, 3.1), thin) * look.tint;
    var colour = green;
    let straw = max(withered, look.snow);
    if straw > 0.0 {
        colour = mix(green, scan(at, 2, 3.4), straw);
    }
    colour *= mix(0.78, 1.18, broad) * mix(0.92, 1.08, small);
    return colour * (1.0 - 0.3 * look.wet);
}

struct Posed { at: vec3<f32>, root: vec3<f32>, share: f32 }

// How high a plant of this kind stands now, 0 when it is not there.
fn stature(kind: i32, tone: f32) -> f32 {
    let open = 1.0 - look.snow;
    switch kind {
        case 1: { return step(tone, look.bloom - 0.001) * (0.75 + 0.25 * look.vigour) * step(look.snow, 0.05); }
        case 2: { return step(tone, look.stems) * mix(1.0, look.vigour, 0.4); }
        case 3: { return (0.35 + 0.65 * look.vigour) * mix(0.15, 1.0, open); }
        case 4: { return (0.45 + 0.55 * look.vigour) * mix(0.1, 1.0, open); }
        default: {
            // Snow buries the grass except for some stalks.
            let buried = mix(open * open, 1.0, step(0.92, tone) * 0.7);
            return look.vigour * (1.0 - 0.3 * look.dry) * buried;
        }
    }
}

// Metres across a pixel per metre of distance, at 1080p.
const PIXEL: f32 = 0.00073;
// Half the width of a blade, metres.
const BLADE_M: f32 = 0.0025;

fn pose(world: vec3<f32>, data: vec4<f32>, life: vec2<f32>, uv: vec2<f32>, time: f32) -> Posed {
    let height = life.x;
    let kind = i32(life.y / 1000.0);
    let end = life.y - f32(kind) * 1000.0;
    let root = world - vec3(data.x, height, data.y);
    let share = data.z;
    let tone = data.w;

    let far = distance(view.world_position.xz, root.xz);
    let away = length(vec2(far, view.world_position.y - root.y));
    var grow = 1.0 - smoothstep(0.75 * end, end, away);
    // The broad far clumps give way to finer plants near by.
    if end > 150.0 {
        grow *= smoothstep(40.0, 75.0, away);
    }
    let tall = stature(kind, tone) * grow;
    if tall < 0.04 {
        return Posed(root - vec3(0.0, 0.1, 0.0), root, share);
    }
    // A plant going away shrinks in every direction, never into a flat shape.
    // Short grass is narrower too, or its tufts would read as lying sticks.
    let width = grow * clamp(tall, 0.4, 1.1);
    var offset = vec3(data.x * width, height * tall, data.y * width);

    // The edges of single blades (white tile): a few millimetres, turned to the
    // eye, and never so thin as to flicker.
    let edge = (uv.x - 0.875) * f32(uv.x > 0.75 && uv.y > 0.75) / 0.05;
    let sight = normalize(root.xz - view.world_position.xz + vec2(0.001, 0.0));
    let half_width = max(BLADE_M, 0.45 * PIXEL * away) * min(grow, 1.0);
    offset += vec3(-sight.y, 0.0, sight.x) * edge * half_width;

    // Gusts travel over the meadow; each plant also trembles on its own.
    let run = root.xz - WIND_TOWARDS * time * 5.0;
    let gust = noise(run / 17.0) * 0.7 + noise(run / 6.0) * 0.3;
    let shiver = sin(time * (3.1 + 2.3 * tone) + dot(root.xz, vec2(1.7, 2.9)));
    let push = WIND_TOWARDS * (0.75 * gust * gust + 0.06 * shiver)
        + vec2(-WIND_TOWARDS.y, WIND_TOWARDS.x) * 0.05 * shiver;
    let bend = push * look.wind * share * max(offset.y, 0.0);
    offset += vec3(bend.x, -0.4 * dot(bend, bend) / max(offset.y, 0.05), bend.y);
    return Posed(root + offset, root, share);
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let index = packed.instance_index;
    let world_from_local = mesh_functions::get_world_from_local(index);
    let world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(packed.position, 1.0)).xyz;
    let now = pose(world, packed.color, packed.uv_b, packed.uv, look.time);
    out.world_position = vec4(now.at, 1.0);
    out.position = position_world_to_clip(now.at);
    out.uv = packed.uv;
    let kind = floor(packed.uv_b.y / 1000.0);
    out.uv_b = vec2(now.share, kind);
    // Every plant a little lighter or darker, warmer or cooler than the next,
    // and rank dark patches among paler ones, as seen from above.
    let tone = packed.color.w;
    let patchy = noise(now.root.xz / 4.3) * 0.6 + noise(now.root.xz / 1.6) * 0.4;
    let shade = mix(0.92, 1.08, fract(tone * 7.31)) * mix(0.9, 1.1, patchy);
    let warm = mix(vec3(0.95, 1.01, 1.03), vec3(1.04, 1.0, 0.93), fract(tone * 13.7));
    out.color = vec4(ground_colour(now.root.xz) * shade * warm, 1.0);

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;

@if(!PREPASS_PIPELINE)
    out.world_normal = normalize(packed.normal);

@if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normalize(packed.normal);

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = vec4(pose(world, packed.color, packed.uv_b, packed.uv, look.before).at, 1.0);

    return out;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let picture = textureSampleBias(atlas, clamped, in.uv, view.mip_bias);
    if picture.a < 0.5 { discard; }

    let share = in.uv_b.x;
    let kind = i32(in.uv_b.y + 0.5);
    let under = in.color.rgb;
    let tile = vec2<u32>(in.uv * 4.0);
    // Mean light of the leaves of each tile, as scripts/grass.py says.
    var light = array<f32, 16>(
        0.060, 0.110, 0.047, 0.052, 0.065, 0.120, 0.077, 0.092,
        0.063, 0.041, 0.092, 0.145, 0.072, 0.064, 0.102, 1.0);
    let lum = dot(picture.rgb, LUMA);
    let detail = mix(1.0, clamp(lum / light[tile.y * 4u + tile.x], 0.4, 1.8), 0.7);
    // The hue of the photograph, at the light of the ground.
    let own = picture.rgb * dot(under, LUMA) / max(lum, 0.004);
    var albedo = mix(under, own, 0.1 * f32(tile.y * 4u + tile.x != 15u)) * detail;

    if kind == FLOWER || kind == WEED {
        // Blossoms are what is not leaf green, and keep their own colour.
        let leaf = smoothstep(0.85, 1.0, picture.g / max(picture.r, 0.001))
            * smoothstep(1.1, 1.5, picture.g / max(picture.b, 0.001));
        let blossom = select(picture.rgb, picture.rgb * 1.5, kind == FLOWER);
        albedo = mix(blossom, albedo, select(max(leaf, 0.65), leaf, kind == FLOWER));
    } else if kind == FERN {
        albedo = mix(picture.rgb * 1.4 * look.tint, under * detail, look.snow);
    } else if kind == STALK {
        albedo = mix(under, vec3(0.30, 0.23, 0.11), 0.65);
    }
    // Darker down among the stems, brighter at the tips.
    // The ground's scan at the foot, shaded as its relief shades it, and only a
    // little lighter towards the tip.
    // Summer grass shades its own foot; winter straw is as pale as its ground.
    let lush = clamp(look.vigour, 0.0, 1.0);
    albedo *= mix(mix(0.9, 0.66, lush), mix(1.2, 0.96, lush), share) * vec3(0.92, 0.99, 0.88);
    if kind == GRASS {
        albedo = mix(albedo, albedo * vec3(1.02, 1.01, 0.9), share * share);
    }

    pbr.material.base_color = vec4(albedo, 1.0);
    pbr.N = normalize(in.world_normal);
    pbr.world_normal = pbr.N;

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr);
    // Light through the leaves, looking towards the sun.
    if lights.n_directional_lights > 0u {
        let towards = lights.directional_lights[0].direction_to_light;
        let through = pow(max(dot(-pbr.V, towards), 0.0), 3.0);
        out.color = vec4(out.color.rgb * (1.0 + 0.7 * through * share), out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr, out.color);
    return out;
}
