// Grass and its company (see grass.rs): plants sink away with distance, stand
// as high as the season lets them, bend in the wind and take the colour of the
// ground they grow from.

import bevy_pbr::render::mesh_bindings::mesh;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;

import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    mesh_view_bindings::lights,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

import kepler_view::scans::meadow::{
    noise, lum, breadth, patches, turned, meadow, growth, turf,
    AERIAL_LAYER, AERIAL_MEAN, NEAR_REPEAT_M, WIDE_REPEAT_M, standing, FOOT_SPAN_M,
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
    plain: f32,
    shrub: vec3<f32>,
    land: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> look: Look;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var ground: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var atlas: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var clamped: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var footings: texture_2d<f32>;

// How short a meadow is grazed and how tall it is left, about its season's height.
const GRAZED: f32 = 0.6;
const RANK: f32 = 1.75;

// Kinds, as in grass/patch.rs.
const GRASS: i32 = 0;
const FLOWER: i32 = 1;
const STALK: i32 = 2;
const WEED: i32 = 3;
const FERN: i32 = 4;
const SHRUB: i32 = 5;
const REED: i32 = 6;

// How far the leaves of a plant face away from the slope they stand on.
const LEAN: f32 = 0.55;
const WIND_TOWARDS = vec2<f32>(0.8, 0.6);

// Finer differences in the ground's colour than this, metres, do not show in
// the plants that stand on it.
const FINEST_M: f32 = 0.3;

fn aerial(at: vec2<f32>, metres: f32) -> vec3<f32> {
    return textureSampleLevel(ground, repeat, at / metres, AERIAL_LAYER, 2.0).rgb / AERIAL_MEAN;
}

// The colour of the ground at a root, as scans/land.wesl has it.
fn ground_colour(at: vec2<f32>) -> vec3<f32> {
    let broad = breadth(at);
    let patchy = patches(aerial(at, NEAR_REPEAT_M), aerial(turned(at), WIDE_REPEAT_M), broad);
    let grass = meadow(at, FINEST_M, broad, patchy, look.tint, look.dry, look.plain);
    var colour = grass;
    let land = i32(look.land);
    // As in land.wesl: heath and desert have their own.
    if land == 0 || land == 2 {
        colour = growth(grass, at, 0.0, 0.0, FINEST_M, look.tint);
    }
    colour = turf(land, colour, at, FINEST_M);
    return mix(colour, vec3(0.250, 0.212, 0.105), 0.6 * look.snow) * (1.0 - 0.3 * look.wet);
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
        case 5: { return mix(0.45, 1.0, open); }
        case 6: { return (0.7 + 0.3 * look.vigour) * mix(0.6, 1.0, open); }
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
    if end > 150.0 && kind != REED {
        grow *= smoothstep(40.0, 75.0, away);
    }
    var tall = stature(kind, tone) * grow;
    if kind == GRASS || kind == STALK {
        // Grazed short here and left rank there, as the ground is coloured, and
        // in tussocks within that.
        tall *= mix(GRAZED, RANK, smoothstep(0.36, 0.70, standing(root.xz)))
            * mix(0.7, 1.35, smoothstep(0.3, 0.7, noise(root.xz / 2.7 + 5.0)));
    }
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
    let now = pose(world, packed.color, packed.uv_b, packed.uv, globals.time);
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
    // Out of the sky's sight at the foot of walls.
    let foot = vec2(now.root.x, -now.root.z) / FOOT_SPAN_M + 0.5;
    let shut = textureSampleLevel(footings, clamped, foot, 0.0).r
        * f32(all(abs(foot - 0.5) < vec2(0.499)));
    out.color = vec4(ground_colour(now.root.xz) * shade * warm * (1.0 - 0.3 * shut), 1.0);

@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = 0;

    // Each plant leans its own way, so that the sun does not light all alike.
    let turn = tone * 251.0;
    let near = 1.0 - smoothstep(25.0, 90.0, distance(now.root, view.world_position));
    out.world_normal = normalize(packed.normal + LEAN * near * now.share * vec3(cos(turn), 0.0, sin(turn)));

    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let picture = textureSampleBias(atlas, clamped, in.uv, view.mip_bias);
    let share = in.uv_b.x;
    // The photographs are cut straight across their feet, which would lie on the
    // ground as ruled strokes; each ends ragged instead.
    let foot = noise(vec2(in.uv.x * 96.0, floor(in.uv.y * 4.0) * 7.0));
    if picture.a < 0.5 || share < 0.16 * foot { discard; }

    let kind = i32(in.uv_b.y + 0.5);
    let under = in.color.rgb;
    let tile = vec2<u32>(in.uv * 4.0);
    // Mean light of the leaves of each tile, as scripts/grass.py says.
    var light = array<f32, 16>(
        0.060, 0.110, 0.047, 0.052, 0.065, 0.120, 0.077, 0.092,
        0.063, 0.041, 0.092, 0.145, 0.072, 0.064, 0.102, 1.0);
    let bright = lum(picture.rgb);
    // From far off a clump is one tone, or the meadow would look speckled.
    let far = smoothstep(25.0, 90.0, distance(in.world_position.xyz, view.world_position));
    let detail = mix(1.0, clamp(bright / light[tile.y * 4u + tile.x], 0.3, 2.0), 0.95 - 0.6 * far);
    // The hue of the photograph, at the light of the ground.
    let own = picture.rgb * lum(under) / max(bright, 0.004);
    var albedo = mix(under, own, 0.1 * f32(tile.y * 4u + tile.x != 15u)) * detail;

    if kind == FLOWER || kind == WEED {
        // Blossoms are what is not leaf green, and keep their own colour.
        let leaf = smoothstep(0.85, 1.0, picture.g / max(picture.r, 0.001))
            * smoothstep(1.1, 1.5, picture.g / max(picture.b, 0.001));
        let blossom = select(picture.rgb, picture.rgb * 1.5, kind == FLOWER);
        albedo = mix(blossom, albedo, select(max(leaf, 0.65), leaf, kind == FLOWER));
    } else if kind == FERN {
        albedo = mix(picture.rgb * 1.4 * look.tint, under * detail, look.snow);
    } else if kind == SHRUB {
        // Its leaves and twigs as photographed, in the shrub's own colour.
        albedo = mix(look.shrub * clamp(detail, 0.45, 1.7), under, 0.55 * look.snow);
    } else if kind == REED {
        // Dark at the foot, paler where the heads catch the light; straw by winter.
        let green = mix(vec3(0.155, 0.125, 0.055), vec3(0.062, 0.080, 0.026), clamp(look.vigour - 0.1, 0.0, 1.0));
        albedo = mix(green * mix(0.45, 1.25, share), under, 0.25) * clamp(detail, 0.5, 1.6);
    } else if kind == STALK {
        albedo = mix(under, vec3(0.30, 0.23, 0.11), 0.65);
    }
    // A plant comes out of the ground in the ground's own colour, so that no
    // seam shows, and catches more light towards its tips.
    let lush = clamp(look.vigour, 0.0, 1.0);
    if kind != SHRUB && kind != REED {
        albedo = mix(under * mix(0.94, 0.86, lush * (1.0 - far)), albedo, smoothstep(0.05, 0.55, share));
    }
    albedo *= mix(0.95, mix(1.2, 1.14, lush), smoothstep(0.1, 0.95, share));
    if kind == GRASS {
        albedo = mix(albedo, albedo * vec3(1.02, 1.01, 0.9), share * share);
    }

    pbr.material.base_color = vec4(albedo, 1.0);
    // Normals that point apart can cancel out between two corners.
    // Under a low sun half of the leaning ones would be black against the rest.
    var upright = 0.001;
    if lights.n_directional_lights > 0u {
        upright = mix(6.0, 0.1, smoothstep(0.1, 0.75, lights.directional_lights[0].direction_to_light.y));
    }
    pbr.N = normalize(normalize(in.world_normal) + vec3(0.0, upright, 0.0));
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
