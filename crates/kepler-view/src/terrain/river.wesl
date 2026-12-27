// Running water. See river.rs for the inputs.
// uv is metres along the river and share of the half width across (-1 to 1, and
// beyond that the shore); uv_b is the half width in metres and the depth in
// mid-stream.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{globals, view},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

import kepler_view::light::across::seen_along;

struct Stream {
    // Colour of deep water, and how fast it swallows the bed, per metre.
    deep: vec3<f32>,
    murk: f32,
    // Metres per second in mid-stream.
    speed: f32,
    rain: f32,
    snow: f32,
    // 1 for the river; next to nothing for a ditch, whose edge is dug straight.
    bays: f32,
    earth: vec3<f32>,
    gravel: vec3<f32>,
    lip: vec3<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> stream: Stream;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var normals: texture_2d_array<f32>;

// Layers of the ground arrays, metres per repeat and mean colours, as in
// scans/land.wesl.
const EARTH: i32 = 4;
const GRAVEL: i32 = 7;
const SCAN_M: f32 = 2.6;
const EARTH_MEAN: vec3<f32> = vec3(0.099, 0.051, 0.022);
const GRAVEL_MEAN: vec3<f32> = vec3(0.197, 0.156, 0.110);
// The shore gives way to grass between these, metres from the water.
const SHORE_ENDS_M: vec2<f32> = vec2(2.4, 4.6);

fn hash(p: vec2<f32>) -> vec2<f32> {
    let q = vec2(dot(p, vec2(127.1, 311.7)), dot(p, vec2(269.5, 183.3)));
    return fract(sin(q) * 43758.547) * 2.0 - 1.0;
}

// Gradient noise: slope in xy, value in z.
fn waves(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = hash(i);
    let gb = hash(i + vec2(1.0, 0.0));
    let gc = hash(i + vec2(0.0, 1.0));
    let gd = hash(i + vec2(1.0, 1.0));
    let a = dot(ga, f);
    let b = dot(gb, f - vec2(1.0, 0.0));
    let c = dot(gc, f - vec2(0.0, 1.0));
    let d = dot(gd, f - vec2(1.0, 1.0));
    let slope = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd)
        + du * (vec2(b, c) - a + u.yx * (a - b - c + d));
    return vec3(slope, a + u.x * (b - a) + u.y * (c - a) + u.x * u.y * (a - b - c + d));
}

// Rings of raindrops.
fn drops(p: vec2<f32>, t: f32) -> vec2<f32> {
    let cell = floor(p);
    let r = hash(cell);
    let age = fract(t * 0.9 + r.x);
    let away = fract(p) - 0.5 - 0.25 * r;
    let d = length(away) + 1.0e-4;
    let ring = sin((d - age * 0.5) * 60.0) * smoothstep(0.08, 0.0, abs(d - age * 0.5)) * (1.0 - age);
    return away / d * ring;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let across = abs(in.uv.y);
    let half = in.uv_b.x;
    // The stream runs along uv.x; all patterns live in its own metres.
    // The sea and the lakes are deeper than any river, and run nowhere.
    let flow = select(vec2(in.uv.x, in.uv.y * half), in.world_position.xz, in.uv_b.y > 15.0);
    let t = globals.time * stream.speed;
    let away = distance(in.world_position.xyz, view.world_position);

    // Metres from the water's edge, negative in it; the edge has bays and spits.
    let at = in.world_position.xz;
    let fray = waves(at * 0.6).z;
    let beyond = (across - 1.0) * half + stream.bays * (2.4 * waves(at * 0.13).z + 0.8 * fray);
    let into = max(1.0 + beyond / half, 0.0);
    let bed = waves(flow * vec2(0.05, 0.13)).z;
    let depth = max(in.uv_b.y * (1.0 - into * into) * (1.0 + 0.9 * bed), 0.0);
    // Quick where it is shallow over stones.
    let riffle = smoothstep(0.7, 0.25, depth) * smoothstep(0.02, 0.2, depth) * step(0.5, stream.bays);

    // Three sizes of ripples, each gone before it is smaller than a pixel.
    let big = waves(flow * vec2(0.22, 0.4) - vec2(t * 0.20, 0.0)).xy * 0.05;
    let middle = waves(flow * vec2(0.8, 1.3) - vec2(t * 0.75, t * 0.06)).xy
        + waves(flow * vec2(1.1, 0.9) - vec2(t * 0.85, -t * 0.09)).xy;
    let small = waves(flow * vec2(3.1, 4.3) - vec2(t * 2.6, t * 0.3)).xy;
    // Glassy pools between ruffled stretches.
    let ruffled = smoothstep(-0.25, 0.35, waves(flow * vec2(0.021, 0.06) - vec2(t * 0.01, 0.0)).z);
    var slope = big * (0.4 + 0.6 * ruffled)
        + middle * (0.008 + 0.022 * ruffled + 0.09 * riffle) * smoothstep(500.0, 120.0, away)
        + small * (0.006 + 0.016 * ruffled + 0.07 * riffle) * smoothstep(120.0, 25.0, away);
    slope += drops(flow * 2.2, globals.time) * 0.35 * stream.rain * smoothstep(80.0, 20.0, away);

    // Into the world: which way the stream runs, from how uv lies on the screen.
    let px = dpdx(in.world_position.xz);
    let py = dpdy(in.world_position.xz);
    let ux = dpdx(in.uv.x);
    let uy = dpdy(in.uv.x);
    let area = px.x * py.y - px.y * py.x;
    var along = vec2(1.0, 0.0);
    if abs(area) > 1.0e-12 {
        along = normalize(vec2(ux * py.y - uy * px.y, uy * px.x - ux * py.x) / area + vec2(1.0e-6, 0.0));
    }
    let side = vec2(-along.y, along.x);
    let tilt = along * slope.x + side * slope.y;
    let surface = vec3(-tilt.x, 1.0, -tilt.y);
    let water = smoothstep(0.03, -0.25, beyond);

    // Stones and earth, bent by the ripples where they lie under water.
    let ground_at = (at + slope * min(depth, 1.0) * 1.5) / SCAN_M;
    let gravel = textureSample(colours, repeat, ground_at, GRAVEL).rgb / GRAVEL_MEAN;
    let earth = textureSample(colours, repeat, ground_at, EARTH).rgb / EARTH_MEAN;
    let relief = textureSample(normals, repeat, ground_at, GRAVEL).xyz * 2.0 - 1.0;
    let stony = smoothstep(-0.25, 0.2, waves(at * 0.21 + 7.0).z + 0.5 * fray);
    var land = mix(stream.earth * earth, stream.gravel * gravel, stony);
    // Slime below the water, wet stones beside it, a dark lip of turf above.
    land *= mix(vec3(1.0), vec3(0.62, 0.66, 0.48), smoothstep(0.0, 0.5, depth));
    let wet = max(1.0 - smoothstep(0.1, 1.5, beyond + 0.8 * fray), 0.6 * stream.rain);
    land *= 1.0 - 0.42 * wet;
    let lip = smoothstep(1.6, 3.2, beyond + 1.6 * fray);
    land = mix(land, stream.lip * earth, lip * 0.75);
    land = mix(land, vec3(0.60, 0.63, 0.69), 0.85 * smoothstep(0.1, 0.6, stream.snow) * smoothstep(0.4, 1.6, beyond));

    // What of the bed still shows, looking through more water at a slant.
    let slant = max(pbr.V.y, 0.18);
    let clear = exp(-depth * stream.murk / slant);
    let foam_grain = waves(flow * vec2(2.3, 5.1) - vec2(t * 1.9, 0.0)).z + 0.5 * waves(flow * vec2(6.0, 11.0) - vec2(t * 4.8, 0.0)).z;
    let foam = riffle * smoothstep(0.32, 0.62, foam_grain) * smoothstep(400.0, 60.0, away) * 0.5;

    // North is -z, and up in the scan.
    let stones = vec3(relief.x, max(relief.z, 0.3), -relief.y);
    pbr.N = normalize(mix(stones, surface, water));
    let seen = mix(mix(stream.deep, land, clear), vec3(0.55, 0.58, 0.58), foam);
    pbr.material.base_color = vec4(mix(land, seen, water), 1.0);
    let smooth_ = mix(mix(0.06, 0.22, smoothstep(60.0, 1500.0, away)), 0.7, foam);
    pbr.material.perceptual_roughness = mix(mix(0.92, 0.45, wet), smooth_, water);
    pbr.material.reflectance = vec3(0.35);
    pbr.material.metallic = 0.0;
    // Asked for so that the opaque picture can be read here; it lets no light
    // through of its own.
    pbr.material.specular_transmission = 0.0;
    // Banks, trees and houses stand mirrored where the picture shows them, the
    // sky everywhere else. The mirror itself is calmer than the ripples, or what
    // it shows would fall to pieces.
    let calm = normalize(vec3(-tilt.x * 0.45, 1.0, -tilt.y * 0.45));
    let bounced = reflect(-pbr.V, calm);
    let fresnel = 0.02 + 0.98 * pow(1.0 - max(dot(pbr.V, calm), 0.0), 5.0);
    let shine = water * (1.0 - foam) * fresnel;
    var bank = vec4(0.0);
    if shine > 0.02 && bounced.y > 0.0 {
        let reach = clamp(away * 0.9, 25.0, 400.0);
        bank = seen_along(in.world_position.xyz + vec3(0.0, 0.05, 0.0), bounced, reach, in.position.xy);
    }
    pbr.specular_occlusion *= 1.0 - bank.a * water;

    let shore = 1.0 - smoothstep(SHORE_ENDS_M.x, SHORE_ENDS_M.y, beyond + 2.2 * fray);
    // Never as far as the rim of the ribbon.
    // A ditch has banks of its own: only the water is drawn.
    let alpha = select(
        smoothstep(0.1, -0.02, beyond),
        max(water, shore) * smoothstep(9.0, 7.0, (across - 1.0) * half),
        stream.bays > 0.5,
    );

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, vec4(apply_pbr_lighting(pbr).rgb, 1.0));
    out.color = vec4(out.color.rgb + bank.rgb * bank.a * shine, alpha);
    return out;
}
