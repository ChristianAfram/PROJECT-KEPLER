// Anything built: one scan per face. See scans/mod.rs for the inputs. The
// vertex colour's alpha is how dry a roof is there; moss grows on the rest.

import bevy_pbr::render::{
    mesh_functions::{get_tag, get_world_from_local},
    mesh_view_bindings::view,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing, visibility_range_dither},
};
import kepler_view::light::gloss::dullness;
import kepler_view::light::contact::{deepened, high_sun};

import kepler_view::scans::meadow::{noise, lum};

// As in scans/mod.rs: the roof coverings, and turf.
const ROOFS: vec2<i32> = vec2<i32>(6, 9);
const TURF: i32 = 12;

// The mip that keeps a scan's blotches and loses its grain, and the last one,
// its mean.
const BLOTCH_LOD: f32 = 4.0;
const MEAN_LOD: f32 = 10.0;
// How much of a roof scan's blotches is taken out.
const EVEN: f32 = 0.7;
// Thatch: its layer, how far apart its laid courses show, and their strength.
const THATCH: i32 = 7;
const COURSE_M: f32 = 0.46;
const COURSE: f32 = 0.26;
// Straw's own finer scan is read a little sharper than its distance asks.
const CRISP: f32 = -0.8;
// Years until straw has lost its yellow, and until moss has the roof.
const STRAW_YEARS: f32 = 9.0;
const MOSS_YEARS: f32 = 20.0;
// Rain splashes earth this high up a wall, metres, and this strong on old ones.
const SPLASH_M: f32 = 0.75;
const SPLASH: f32 = 0.62;
const SPLASHED: vec3<f32> = vec3<f32>(0.090, 0.066, 0.042);
const MOSS: vec3<f32> = vec3<f32>(0.058, 0.074, 0.020);
const MOSS_OLD: vec3<f32> = vec3<f32>(0.105, 0.088, 0.034);

// The ground before a wall lies in the wall's own shade: its foot gets this much
// less light than its head, up to this height in metres.
const FOOT_SHUT: f32 = 0.34;
const FOOT_M: f32 = 1.5;
// New straw is glossy, dressed stone and lime a little: how much smoother than its
// scan a covering of straw is, and how much more it mirrors.
const STRAW_GLOSS: vec2<f32> = vec2<f32>(0.68, 1.5);

// Clay plaster that hands have spread, marked by the vertex colour's alpha.
const CLAY: i32 = 0;
const HAND_LAID: f32 = 1.5;
// The reach of one sweep of the hand, and how far apart the fingers leave ridges.
const SWEEP_M: f32 = 0.42;
const FINGER_M: f32 = 0.034;
// Timber: every fence, cart and barrel has weathered in its own way.
const PLANKS: i32 = 4;
const BARK: i32 = 10;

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

// Noise of a size in metres, gone to its mean before it can shimmer.
fn grain(q: vec2<f32>, metres: vec2<f32>, footprint: f32) -> f32 {
    let seen = 1.0 - smoothstep(0.25, 0.8, footprint / min(metres.x, metres.y));
    return mix(0.5, noise(q / metres), seen);
}

// How much of a place moss covers, 0..1: cushions a hand to a forearm across,
// run together where it is dampest, on the side that the sun misses and in the
// hollows of the covering. `q` is metres along and up the surface.
fn moss(q: vec2<f32>, damp: f32, north: f32, hollow: f32, footprint: f32) -> f32 {
    let w = clamp(damp * (0.65 + 0.6 * north), 0.0, 1.0);
    let bed = grain(q + 17.0, vec2(1.7, 1.1), footprint);
    let cushion = grain(q, vec2(0.34, 0.24), footprint);
    let crumb = grain(q + 5.0, vec2(0.09, 0.07), footprint);
    let n = 0.45 * bed + 0.35 * cushion + 0.2 * crumb + 0.25 * hollow;
    let least = 0.92 - 0.55 * w;
    return smoothstep(least, least + 0.22, n) * smoothstep(0.02, 0.2, w);
}

struct Plaster { tilt: vec2<f32>, tint: vec3<f32> }

// Sweeps of the hand, patches that were mended with other earth, and cracks
// where nobody mended. `q` is metres along and up the wall.
fn plaster(q: vec2<f32>, footprint: f32) -> Plaster {
    var out: Plaster;
    let mended = smoothstep(0.60, 0.65, 0.75 * grain(q + 23.0, vec2(1.25, 0.8), footprint)
        + 0.25 * grain(q + 9.0, vec2(0.17, 0.17), footprint));
    out.tint = mix(vec3(1.0), vec3(1.20, 1.16, 1.08), mended);
    // Each sweep an arc about an elbow somewhere below.
    let near = 1.0 - smoothstep(0.2, 0.7, footprint / FINGER_M);
    if near > 0.0 {
        let grid = q / SWEEP_M + 0.35 * vec2(noise(q * 3.1), noise(q * 3.1 + 40.0));
        let cell = floor(grid);
        let turn = 6.2832 * noise(cell * 1.7 + 0.5);
        let from_elbow = grid - cell - 0.5 + 0.85 * vec2(cos(turn), sin(turn));
        let far = length(from_elbow);
        let rim = max(abs(grid.x - cell.x - 0.5), abs(grid.y - cell.y - 0.5));
        let force = near * (1.0 - smoothstep(0.25, 0.5, rim)) * (0.3 + 0.7 * noise(cell * 2.3 + 7.0));
        let ridge = 6.2832 * far * SWEEP_M / FINGER_M;
        out.tilt = from_elbow / max(far, 0.01) * cos(ridge) * 0.16 * force;
        out.tint *= 1.0 + 0.06 * sin(ridge) * force;
    }
    // A crack runs where a slow noise crosses its middle, jagged by a quick one.
    let wide = 0.006 + 0.7 * footprint;
    let bent = q + 0.07 * (vec2(noise(q / 0.09), noise(q / 0.09 + 60.0)) - 0.5);
    let off = abs(noise(bent / vec2(0.85, 1.2) + 5.0) - 0.5);
    let open = (1.0 - smoothstep(0.4 * wide, 1.4 * wide, off)) * min(0.009 / wide, 1.0);
    let neglected = smoothstep(0.42, 0.6, noise(q / 1.9 + 33.0)) * (1.0 - mended);
    out.tint *= 1.0 - 0.75 * open * neglected;
    return out;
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
    var scan = textureSampleBias(colours, repeat, uv, layer, select(0.0, CRISP, layer == THATCH)).rgb;
    let arm = textureSample(arms, repeat, uv, layer).rgb;
    var n = textureSample(normals, repeat, uv, layer).xyz * 2.0 - 1.0;
    let stroke = min(length(dpdx(in.uv)), length(dpdy(in.uv))) * 1.5;
    if layer == CLAY && in.color.a > HAND_LAID {
        let worked = plaster(in.uv, stroke);
        n = normalize(n + vec3(worked.tilt, 0.0));
        scan *= worked.tint;
    }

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
    let roofing = layer >= ROOFS.x && layer <= ROOFS.y;
    // Metres along and up the face, and how many of them a pixel takes.
    let q = in.uv;
    let footprint = min(length(dpdx(q)), length(dpdy(q))) * 1.5;
    let span = max(length(dpdx(uv)), length(dpdy(uv)));
    var hollow = 0.0;
    var down_slope = uneven;
    if roofing {
        // The scans are blotched far coarser than any real covering: most of
        // that is taken out, and streaks running down the slope put in.
        let lod = max(BLOTCH_LOD, log2(max(span, 1.0e-6) * 1024.0));
        let low = lum(textureSampleLevel(colours, repeat, uv, layer, lod).rgb);
        let mean = lum(textureSampleLevel(colours, repeat, uv, layer, MEAN_LOD).rgb);
        scan *= mix(1.0, clamp(mean / max(low, 0.005), 0.55, 1.7), EVEN);
        hollow = clamp(1.0 - lum(scan) / max(mean, 0.005), -0.5, 0.5);
        down_slope = 1.0 + 0.30 * (grain(q, vec2(0.45, 2.6), footprint) - 0.5)
            + 0.04 * blot(p * 0.9);
        if layer == THATCH {
            // Laid in courses from the eave up, each butt a ragged line in its
            // own shade, and patched where it was mended: newer straw is paler.
            let rows = (q.y + 0.34 * (grain(q, vec2(0.7, 4.0), footprint) - 0.5)) / COURSE_M;
            let near = 1.0 - smoothstep(0.2, 0.5, footprint / COURSE_M);
            down_slope *= 1.0 + COURSE * (smoothstep(0.05, 0.7, fract(rows)) - 0.65) * near;
            down_slope *= 0.90 + 0.24 * smoothstep(0.3, 0.7, grain(q + 51.0, vec2(2.3, 1.5), footprint));
        }
    }
    // How much of the light the ground at the foot of a wall shuts off.
    var at_foot = 0.0;
    // How old roof and walls are, see settlement/wear.rs.
    let tag = get_tag(in.instance_index);
    let ages = (tag & 1u) == 1u;
    let roof_years = f32((tag >> 1u) & 127u);
    let wall_years = f32((tag >> 8u) & 127u);
    // Straw drinks the rain and goes dark; stone and clay less.
    let soak = select(0.24, 0.40, roofing);
    var colour = scan * in.color.rgb * down_slope * (1.0 - soak * wet);
    var damp = max(1.0 - in.color.a, 0.0);
    if ages && roofing {
        let grown = smoothstep(2.0, MOSS_YEARS, roof_years);
        let shaded = clamp(-1.4 * normalize(in.world_normal).z, 0.0, 1.0);
        damp = clamp(damp * (0.25 + 1.0 * grown) + 0.45 * grown * shaded, 0.0, 1.0);
    }
    if !ages && (layer == PLANKS || layer == BARK) {
        let stands = get_world_from_local(in.instance_index)[3].xz;
        let silver = noise(stands * 5.3);
        colour *= mix(vec3(1.10, 0.98, 0.86), vec3(0.90, 0.95, 1.0), silver)
            * (0.74 + 0.52 * noise(stands * 7.9 + 11.0));
    }
    if damp > 0.01 && snow < 0.99 {
        // North is -z.
        let north = clamp(0.5 - 1.1 * normalize(in.world_normal).z, 0.0, 1.0);
        let cover = moss(q, damp, north, hollow, footprint) * smoothstep(-0.1, 0.25, N.y);
        let old = mix(MOSS, MOSS_OLD, grain(q + 31.0, vec2(0.8, 0.8), footprint));
        let light = clamp(1.0 + 1.6 * (grain(q + 9.0, vec2(0.07, 0.07), footprint) - 0.5) - 0.6 * hollow, 0.4, 1.7);
        colour = mix(colour, old * light * (1.0 - 0.35 * wet), 0.88 * cover);
    }
    if layer == THATCH {
        // Straw is yellow for a year or two; after that it greys and browns,
        // each roof at its own pace and fastest where it stays damp.
        let house = noise(p.xz / 9.0 + 3.0) - 0.5;
        let patchy = grain(q + 77.0, vec2(1.3, 0.9), footprint) - 0.5;
        var years = 0.55 + 1.3 * house;
        if ages { years = 0.06 + 0.84 * smoothstep(0.0, STRAW_YEARS, roof_years + 3.0 * house); }
        let age = clamp(years + 0.5 * patchy + 0.4 * damp, 0.04, 0.9);
        let old = lum(colour) * vec3(1.17, 0.97, 0.72) * (0.68 + 0.5 * patchy);
        colour = mix(colour * (1.0 - 0.12 * age), old, age);
    }
    if ages && !roofing && N.y < 0.6 {
        // Earth splashed up the foot of the walls, higher where the ground is
        // soft, and runs of damp under it.
        let foot = p.y - get_world_from_local(in.instance_index)[3].y;
        at_foot = FOOT_SHUT * high_sun() * (1.0 - smoothstep(0.0, FOOT_M, foot));
        let along = p.x + p.z;
        let high = SPLASH_M * (0.55 + 0.9 * grain(vec2(along, 3.0), vec2(1.3, 1.0), footprint)
            + 0.35 * (grain(vec2(along, foot), vec2(0.16, 0.22), footprint) - 0.5));
        let old = 0.45 + 0.55 * smoothstep(0.0, 12.0, wall_years);
        let splashed = (1.0 - smoothstep(0.1 * high, high, foot)) * old * (1.0 - snow);
        colour = mix(colour, min(colour, SPLASHED * (1.0 + 0.4 * hollow)) * 0.85, SPLASH * splashed);
        // Above it the wall is only a little greyer than the day it was limed.
        colour *= 1.0 - 0.10 * old * smoothstep(0.35, 0.75, grain(vec2(along, foot * 0.3), vec2(0.8, 0.9), footprint));
    }
    if layer == TURF {
        // Grass on a roof or a wall greens and withers with the month.
        let bright = dot(colour, vec3(0.2126, 0.7152, 0.0722));
        // The scan's yellow leaves would stand out as stains on a roof.
        colour = mix(colour, bright * vec3(0.92, 1.05, 0.42), 0.6);
        let withered = bright * vec3(1.25, 1.0, 0.62);
        colour = mix(colour * season.tint, withered, max(season.dry, 0.85 * min(season.snow * 1.5, 1.0)));
    }
    pbr.material.base_color = vec4(mix(colour, vec3(0.87, 0.865, 0.86), snow), 1.0);
    // A wet roof gleams; a wet wall only darkens.
    let gleam = select(0.6, 0.85, roofing) * wet * smoothstep(-0.1, 0.4, N.y);
    let gloss = select(vec2(1.0), STRAW_GLOSS, layer == THATCH && snow < 0.5);
    pbr.material.perceptual_roughness = mix(max(arm.g * gloss.x, 0.3), select(0.3, 0.2, roofing), gleam);
    pbr.material.reflectance *= gloss.y * (1.0 + 0.6 * gleam);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion = deepened(pbr.diffuse_occlusion) * arm.r * (1.0 - at_foot);

    // Shadows are looked up a little off the face: a wall uneven by a few
    // centimetres would otherwise throw torn patches of shade on itself.
    let away = distance(p, view.world_position);
    pbr.world_position = vec4(p + N * (0.03 + 0.0015 * min(away, 100.0)), 1.0);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    out.color.a = dullness(pbr);
    return out;
}
