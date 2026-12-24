// The fields: ploughland, drills, growing and ripe grain and stubble, drawn
// from the state the sim gives each strip. See fields.rs for the vertex data.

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

struct Plots {
    soil_wet: vec4<f32>,
    soil_dry: vec4<f32>,
    margin: array<vec4<f32>, 3>,
    basins: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> plots: Plots;
// Length of one watered basin, metres.
const BASIN_M: f32 = 9.0;

// As in fields.rs; a field's strips are stretched to fill it evenly.
const STRIP_M: f32 = 8.0;
const MARGIN_M: f32 = 2.0;
const BARE: i32 = 0;
const SOWN: i32 = 1;
const CROP: i32 = 2;
const RIPE: i32 = 3;
const STUBBLE: i32 = 4;
// The soil scan in the ground arrays and its mean colour.
const SOIL_LAYER: i32 = 4;
const SOIL_MEAN: vec3<f32> = vec3(0.099, 0.051, 0.022);

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

// How much of something this many metres across can be shown.
fn seen(metres: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(0.2, 0.6, footprint / metres);
}

fn detail(at: vec2<f32>, metres: f32, footprint: f32) -> f32 {
    let s = seen(metres, footprint);
    if s <= 0.0 { return 0.5; }
    return mix(0.5, noise(at / metres), s);
}

struct Surface { colour: vec3<f32>, tilt: f32, rough: f32 }

// Lines along the strip, `metres` apart: their height -1..1 and slope.
fn rows(u: f32, metres: f32, footprint: f32) -> vec2<f32> {
    let a = u / metres * 6.2831853;
    return vec2(sin(a), cos(a)) * seen(metres, footprint);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let at = in.world_position.xz;
    let kind = i32(in.color.r + 0.5);
    let grown = in.color.g;
    let tone = in.color.b;
    let angle = in.color.a;
    let local = in.uv;
    let size = in.uv_b;
    let dx = dpdx(at);
    let dy = dpdy(at);
    let footprint = min(length(dx), length(dy)) * 1.5;
    // Ploughing is never ruler straight.
    let u = local.x + 0.5 * (noise(vec2(local.y / 23.0, tone * 31.0)) - 0.5);
    let across = u * max(round(size.x / STRIP_M), 1.0) / size.x;
    let strip_tone = hash(vec2(floor(across), tone * 97.0));

    let broad = noise(at / 71.0 + 3.0);
    let patchy = detail(at, 17.0, footprint);
    let clump = detail(at, 3.1, footprint);
    let fine = detail(at, 0.6, footprint);

    // The soil under everything.
    let uv = at / 2.6;
    let k = smoothstep(0.3, 0.7, noise(at / 5.0));
    let a = textureSample(colours, repeat, uv, SOIL_LAYER).rgb;
    let b = textureSample(colours, repeat, uv * 0.71 + 0.37, SOIL_LAYER).rgb;
    let grain = mix(a, b, k) / SOIL_MEAN;
    let n = textureSample(normals, repeat, uv, SOIL_LAYER).xyz * 2.0 - 1.0;
    var soil = mix(plots.soil_wet.rgb, plots.soil_dry.rgb, season.dry)
        * (0.35 + 0.65 * grain) * (0.75 + 0.5 * broad) * (0.85 + 0.3 * patchy);

    var s = Surface(soil, 0.0, 0.93);
    // 1 where the plants hide the soil altogether.
    var cover = 0.0;
    switch kind {
        case 0: {
            let furrow = rows(u, 0.62, footprint);
            s.colour = soil * (1.0 + 0.3 * furrow.x) * (0.8 + 0.4 * clump);
            s.tilt = furrow.y * 0.75;
            // Weeds taking hold on land left alone.
            let weeds = smoothstep(0.64, 0.82, patchy * 0.55 + clump * 0.45);
            s.colour = mix(s.colour, vec3(0.085, 0.110, 0.030) * season.tint, weeds * 0.65);
        }
        case 1: {
            let drill = rows(u, 0.34, footprint);
            s.colour = soil * 0.82 * (1.0 + 0.10 * drill.x);
            s.tilt = drill.y * 0.28;
            // They come up unevenly.
            let come = smoothstep(0.3, 0.75, clump * 0.55 + patchy * 0.45);
            let sprout = smoothstep(0.55, 0.95, drill.x + 0.9 * (fine - 0.5) + 0.25) * seen(0.34, footprint);
            s.colour = mix(s.colour, vec3(0.125, 0.170, 0.055), sprout * come * 0.45);
            s.colour *= 0.8 + 0.4 * noise(at / 29.0);
        }
        case 2: {
            cover = smoothstep(0.02, 0.55, grown);
            var leaf = mix(vec3(0.150, 0.215, 0.040), vec3(0.075, 0.130, 0.036), smoothstep(0.25, 0.75, grown));
            // Ears pale the crop before it turns.
            leaf = mix(leaf, vec3(0.190, 0.200, 0.070), smoothstep(0.75, 1.0, grown) * (0.4 + 0.6 * broad));
            leaf = mix(leaf, vec3(0.340, 0.250, 0.095), season.dry * (0.35 + 0.6 * patchy));
            leaf *= (0.72 + 0.56 * patchy) * (0.80 + 0.4 * clump) * (0.75 + 0.5 * fine);
            let row = rows(u, 0.5, footprint);
            let plant = clamp(cover * 1.25 + row.x * 0.6 * (1.0 - cover) - 0.6 * (1.0 - clump) * (1.0 - cover), 0.0, 1.0);
            s.colour = mix(soil * 0.85, leaf, plant);
            s.tilt = row.y * 0.3 * (1.0 - 0.7 * cover);
        }
        case 3: {
            cover = 1.0;
            var gold = mix(vec3(0.405, 0.255, 0.060), vec3(0.480, 0.350, 0.130), season.dry);
            gold = mix(gold, vec3(0.270, 0.230, 0.065), smoothstep(0.55, 0.8, broad) * 0.55);
            // Where wind and rain laid it over.
            let laid = smoothstep(0.66, 0.74, noise(at / 9.0 + 11.0) * 0.6 + patchy * 0.4);
            gold = mix(gold, gold * vec3(1.25, 1.2, 1.1), laid);
            let row = rows(u, 0.5, footprint);
            s.colour = gold * (0.75 + 0.5 * patchy) * (0.8 + 0.4 * clump) * (0.65 + 0.7 * fine)
                * (1.0 + 0.1 * row.x);
            s.tilt = row.y * 0.25 + 0.5 * (clump - 0.5);
            s.rough = 0.8;
        }
        case 4: {
            let row = rows(u, 0.42, footprint);
            let straw = vec3(0.390, 0.285, 0.115) * (0.7 + 0.6 * fine) * (0.8 + 0.4 * patchy);
            let stalks = mix(0.55, smoothstep(-0.2, 0.8, row.x + fine - 0.5), seen(0.42, footprint));
            s.colour = mix(soil, straw, clamp(stalks * (0.7 + 0.6 * clump), 0.0, 1.0));
            // The paths of the reapers.
            let swath = rows(u + 0.6 * noise(at / 13.0), 2.7, footprint);
            s.colour *= 1.0 + 0.17 * swath.x;
            s.tilt = row.y * 0.3 + swath.y * 0.15;
        }
        default: {}
    }
    s.colour *= 0.9 + 0.2 * strip_tone;

    // The old ridge and furrow: each strip heaped to its middle.
    let part = fract(across);
    let gutter = (1.0 - smoothstep(0.02, 0.09, min(part, 1.0 - part))) * seen(1.0, footprint);
    s.colour *= 1.0 - 0.3 * gutter * (1.0 - 0.5 * cover);
    s.tilt += cos(part * 3.14159) * 0.22 * (1.0 - 0.5 * cover);
    // Irrigated plots: low banks of earth round basins that take the water in
    // turn, some still dark from it.
    var along_tilt = 0.0;
    if plots.basins.x > 0.5 {
        // Each strip is cut at its own places, by hand.
        let k = floor(across);
        let v = local.y / BASIN_M + hash(vec2(k, tone * 41.0))
            + 0.22 * (noise(vec2(k * 7.0, local.y / 17.0)) - 0.5);
        let apart = vec2(min(part, 1.0 - part) * STRIP_M, min(fract(v), 1.0 - fract(v)) * BASIN_M);
        let ragged = 0.55 * (noise(at / 1.3) - 0.5) + 0.3 * (fine - 0.5);
        let bank = (1.0 - smoothstep(0.08, 0.5, min(apart.x, apart.y) + ragged)) * seen(1.2, footprint);
        let water = step(0.66, hash(vec2(k, floor(v) + tone * 53.0))) * (1.0 - season.dry);
        s.colour *= 1.0 - 0.3 * water * (1.0 - 0.7 * cover);
        let earth = mix(plots.margin[0].rgb, plots.margin[1].rgb, clump) * (0.6 + 0.7 * fine);
        s.colour = mix(s.colour, earth, bank * (0.85 - 0.35 * cover) * (0.6 + 0.6 * patchy));
        // Up one side of a bank and down the other.
        let near = 1.0 - smoothstep(vec2(0.0), vec2(0.6), apart + ragged);
        s.tilt += near.x * select(0.45, -0.45, part < 0.5) * seen(1.2, footprint);
        along_tilt = near.y * select(0.45, -0.45, fract(v) < 0.5) * seen(1.2, footprint);
    }

    // Grass creeping in from the margins.
    let edge = min(min(local.x, size.x - local.x), min(local.y, size.y - local.y)) - MARGIN_M;
    let ragged = edge + 1.6 * (noise(at / 2.3) - 0.5) + 0.7 * (fine - 0.5);
    let grassy = 1.0 - smoothstep(0.05, 0.8, ragged);
    var grass = mix(plots.margin[0].rgb, plots.margin[1].rgb, smoothstep(0.5, 0.8, clump))
        * season.tint * (0.7 + 0.6 * fine);
    grass = mix(grass, plots.margin[2].rgb, season.dry * 0.7);
    s.colour = mix(s.colour, grass, grassy);
    s.tilt *= 1.0 - grassy;

    // Snow gathers in the furrows first; stalks stand out of it.
    let lies = season.snow * 1.6 - 0.8 * detail(at, 0.7, footprint) - 0.35 * clump + 0.25 * gutter
        - select(0.0, 0.3, kind == STUBBLE);
    let snow = smoothstep(0.0, 0.3, lies) * smoothstep(0.0, 0.1, season.snow);
    s.colour = mix(s.colour, vec3(0.72, 0.75, 0.80), snow);
    s.rough = mix(s.rough, 0.7, snow);

    let wet = season.wet * (1.0 - snow);
    s.colour *= 1.0 - 0.3 * wet;
    s.rough = mix(s.rough, 0.6, wet * (1.0 - cover));

    let bare = (1.0 - cover) * (1.0 - snow);
    let tilt = vec2(n.xy * 0.9 * bare) * seen(2.6, footprint * 4.0);
    let east = vec3(cos(angle), 0.0, -sin(angle));
    let north = vec3(-sin(angle), 0.0, -cos(angle));
    let up = normalize(in.world_normal);
    pbr.N = normalize(up + east * s.tilt + north * (0.2 * (clump - 0.5) * cover + along_tilt * (1.0 - grassy))
        + vec3(1.0, 0.0, 0.0) * tilt.x + vec3(0.0, 0.0, -1.0) * tilt.y);

    pbr.material.base_color = vec4(s.colour, 1.0);
    pbr.material.perceptual_roughness = s.rough;
    pbr.material.metallic = 0.0;

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
