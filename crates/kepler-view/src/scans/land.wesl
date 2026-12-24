// The ground: scans for relief and grain, coloured from our own palette and
// blended by what the valley is made of, the season and the weather. At most two
// scans are read per pixel. See scans/mod.rs for the inputs.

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
const REACH_M: f32 = 3.0;

// Kinds of ground, each with the scan that gives it grain and relief.
const MEADOW: i32 = 0;
const FOREST: i32 = 1;
const SOIL: i32 = 2;
const PATH: i32 = 3;
const ROCK: i32 = 4;
const GRAVEL: i32 = 5;
const COBBLES: i32 = 6;
const SNOW: i32 = 7;
const KINDS: i32 = 8;
// Layers of the ground arrays, as listed in scripts/textures.py.
const LAYERS = array<i32, 8>(0, 3, 4, 5, 6, 7, 9, 8);
// Metres per repeat.
const METRES = array<f32, 8>(2.4, 3.3, 2.6, 3.2, 8.0, 2.6, 3.0, 4.0);
// How strongly each scan's relief shows.
const RELIEF = array<f32, 8>(1.1, 1.3, 1.4, 1.0, 1.5, 1.2, 1.2, 0.5);
// The mean colour of each scan, linear, to divide it out.
const MEANS = array<vec3<f32>, 8>(
    vec3(0.320, 0.236, 0.106), vec3(0.292, 0.248, 0.120), vec3(0.099, 0.051, 0.022),
    vec3(0.181, 0.144, 0.079), vec3(0.232, 0.146, 0.084), vec3(0.197, 0.156, 0.110),
    vec3(0.302, 0.275, 0.231), vec3(0.379, 0.379, 0.389));
// How much of the scan's own colour differences stay.
const KEEP = array<f32, 8>(0.35, 0.5, 0.8, 0.7, 0.35, 0.8, 0.8, 0.3);
// The aerial scan that gives the far ground its patches.
const AERIAL_LAYER: i32 = 10;
const AERIAL_MEAN: vec3<f32> = vec3(0.171, 0.123, 0.028);

// Beyond these distances from the village the woods are drawn as a canopy.
const CANOPY_FROM_M: f32 = 1100.0;
const CANOPY_FULL_M: f32 = 2400.0;
const CROWN_M: f32 = 13.0;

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

// Noise of a size in metres that fades to its mean before it can shimmer.
fn detail(at: vec2<f32>, metres: f32, footprint: f32) -> f32 {
    let seen = 1.0 - smoothstep(0.2, 0.6, footprint / metres);
    if seen <= 0.0 { return 0.5; }
    let turned = vec2(at.x * 0.8 - at.y * 0.6, at.x * 0.6 + at.y * 0.8);
    return mix(0.5, noise(turned / metres + metres), seen);
}

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

struct Sum { colour: vec3<f32>, slope: vec2<f32>, ao: f32, rough: f32 }

struct Pixel {
    at: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    footprint: f32,
    // Height and the screen's rates of it, for faces that stand up.
    y: f32,
    dydx: f32,
    dydy: f32,
    up: vec3<f32>,
}

// One scan, its repeat broken up by shifting it about from patch to patch.
fn lay(sum: ptr<function, Sum>, kind: i32, px: Pixel, target_colour: vec3<f32>, share: f32) {
    let layer = LAYERS[kind];
    let s = 1.0 / METRES[kind];
    var uv = px.at * s;
    var dx = px.dx * s;
    var dy = px.dy * s;
    var side = vec3(0.0);
    // Stone faces are read from the side, or they would smear down the slope.
    let steep = kind == ROCK && px.up.y < 0.8;
    if steep {
        let east = abs(px.up.x) > abs(px.up.z);
        let along = select(vec3(px.at.x, px.dx.x, px.dy.x), vec3(px.at.y, px.dx.y, px.dy.y), east);
        uv = vec2(along.x, -px.y) * s;
        dx = vec2(along.y, -px.dydx) * s;
        dy = vec2(along.z, -px.dydy) * s;
    }
    let k = noise(uv * 0.37) * 6.0;
    let i = floor(k);
    let f = smoothstep(0.25, 0.75, fract(k));
    let off_a = sin(vec2(3.0, 7.0) * i);
    let off_b = sin(vec2(3.0, 7.0) * (i + 1.0));
    let a = textureSampleGrad(colours, repeat, uv + off_a, layer, dx, dy).rgb;
    let b = textureSampleGrad(colours, repeat, uv + off_b, layer, dx, dy).rgb;
    let scan = mix(a, b, f);
    let main = uv + select(off_b, off_a, f < 0.5);
    let arm = textureSampleGrad(arms, repeat, main, layer, dx, dy).rgb;
    let n = textureSampleGrad(normals, repeat, main, layer, dx, dy).xyz * 2.0 - 1.0;
    let mean = MEANS[kind];
    let grain = mix(vec3(lum(scan) / lum(mean)), scan / mean, KEEP[kind]);
    (*sum).colour += target_colour * grain * share;
    (*sum).slope += n.xy / max(n.z, 0.3) * RELIEF[kind] * share;
    (*sum).ao += arm.r * share;
    (*sum).rough += arm.g * share;
}

// Grass of every kind in one place: fresh, yellowing, clover, straw and bare.
fn meadow(px: Pixel, broad: f32, patchy: f32) -> vec3<f32> {
    let at = px.at;
    let f = px.footprint;
    let mid = detail(at, 23.0, f);
    let small = detail(at, 6.0, f);
    let tuft = detail(at, 1.3, f);
    var c = vec3(0.125, 0.155, 0.050);
    c = mix(c, vec3(0.210, 0.210, 0.072), smoothstep(0.42, 0.72, patchy + 0.25 * (mid - 0.5)));
    c = mix(c, vec3(0.082, 0.128, 0.042), smoothstep(0.55, 0.85, broad * 0.5 + mid * 0.6 - 0.05));
    // Clover in roundish colonies, its flowers paling it a little.
    let clover = smoothstep(0.62, 0.74, detail(at + 71.0, 9.0, f) * 0.7 + tuft * 0.3);
    c = mix(c, vec3(0.092, 0.152, 0.064), clover * 0.8);
    let straw = smoothstep(0.52, 0.8, small * 0.55 + tuft * 0.45 + 0.35 * (patchy - 0.5));
    c = mix(c, vec3(0.300, 0.245, 0.110), straw * 0.75);
    let bare = smoothstep(0.70, 0.82, detail(at + 13.0, 3.7, f) * 0.6 + small * 0.4);
    c *= season.tint;
    // Earth keeps its colour whatever the month does to the grass.
    c = mix(c, vec3(0.125, 0.092, 0.055), bare * 0.65);
    let parched = clamp(season.dry * (0.75 + 0.9 * (broad - 0.35)) + 0.3 * season.dry * (mid - 0.5), 0.0, 1.0);
    c = mix(c, vec3(0.250, 0.212, 0.105), parched * 0.75);
    // The grain of blades and tufts, gone before it aliases.
    return c * (0.80 + 0.40 * tuft) * (0.86 + 0.28 * detail(at, 0.45, f));
}

// Wild growth that changes a hillside's hue: bracken, heath, rushes, dry ridges.
fn growth(c: vec3<f32>, at: vec2<f32>, steep: f32, damp: f32, f: f32) -> vec3<f32> {
    let far_out = smoothstep(450.0, 1300.0, length(at));
    if far_out <= 0.0 { return c; }
    let rag = detail(at, 41.0, f) - 0.5;
    let heath = smoothstep(0.60, 0.80, noise(at / 290.0 + 5.0) + 0.55 * rag
        + 0.35 * (noise(at / 97.0) - 0.5) + steep * 1.3);
    let heath_colour = mix(vec3(0.100, 0.072, 0.048), vec3(0.135, 0.100, 0.038), noise(at / 131.0));
    let ridge = smoothstep(0.60, 0.76, noise(at / 470.0 + 19.0) + 0.3 * rag);
    let rush = smoothstep(0.66, 0.76, noise(at / 180.0 + 37.0) + 0.35 * rag + damp * 0.3);
    var out = mix(c, vec3(0.215, 0.180, 0.075) * season.tint, ridge * 0.6 * far_out);
    out = mix(out, vec3(0.055, 0.075, 0.032), rush * 0.7 * far_out);
    return mix(out, heath_colour, heath * 0.65 * far_out);
}

struct Canopy { colour: vec3<f32>, slope: vec2<f32> }

// The woods seen from far off: crowns side by side with shade between them.
fn canopy(at: vec2<f32>, footprint: f32) -> Canopy {
    let seen = 1.0 - smoothstep(0.25, 0.8, footprint / CROWN_M);
    let fir = smoothstep(0.42, 0.62, noise(at / 260.0 + 66.0));
    var colour = mix(vec3(0.052, 0.082, 0.022) * mix(vec3(1.0), season.tint, 0.8),
                     vec3(0.018, 0.038, 0.020), fir);
    colour *= 0.7 + 0.6 * detail(at, 57.0, footprint);
    var slope = vec2(0.0);
    var shade = 1.0;
    if seen > 0.0 {
        let p = at / CROWN_M;
        let cell = floor(p);
        var best = 9.0;
        var to = vec2(0.0);
        var tone = 0.5;
        let side = select(vec2(-1.0), vec2(1.0), fract(p) > vec2(0.5));
        for (var k = 0; k < 4; k++) {
            let c = cell + side * vec2(f32(k & 1), f32(k >> 1));
            let middle = c + 0.2 + 0.6 * vec2(hash(c), hash(c + 17.3));
            let d = p - middle;
            let q = dot(d, d);
            if q < best {
                best = q;
                to = d;
                tone = hash(c + 41.0);
            }
        }
        let crown = 1.0 - smoothstep(0.15, 0.55, best);
        shade = mix(1.0, (0.35 + 1.05 * crown) * (0.75 + 0.5 * tone), seen);
        slope = to * 1.9 * seen;
    }
    return Canopy(colour * shade, slope);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let made_of = in.color;
    let world = in.world_position.xyz;
    let at = world.xz;
    var px: Pixel;
    px.at = at;
    px.dx = dpdx(at);
    px.dy = dpdy(at);
    px.y = world.y;
    px.dydx = dpdx(world.y);
    px.dydy = dpdy(world.y);
    px.up = normalize(in.world_normal);
    // The finer of the two axes: the ground is mostly seen at a slant.
    let footprint = min(length(px.dx), length(px.dy)) * 1.5;
    px.footprint = footprint;
    let steep = 1.0 - px.up.y;

    // Patches from the size of a garden to that of a farm.
    let broad = noise(at / 610.0) * 0.6 + noise(at / 173.0) * 0.4;
    let small = detail(at, 37.0, footprint) * 0.6 + detail(at, 9.0, footprint) * 0.4;
    // Each gone before its own repeat could show.
    let aerial = mix(textureSample(colours, repeat, at / 97.0, AERIAL_LAYER).rgb / AERIAL_MEAN,
                     vec3(1.0), smoothstep(1.0, 5.0, footprint));
    let turned = vec2(at.x * 0.6 - at.y * 0.8, at.x * 0.8 + at.y * 0.6);
    let wide_aerial = textureSample(colours, repeat, turned / 733.0, AERIAL_LAYER).rgb / AERIAL_MEAN;
    let patchy = clamp(0.5 + 0.55 * (lum(aerial) - 1.0) + 0.9 * (lum(wide_aerial) - 1.0)
        + 0.5 * (broad - 0.5), 0.0, 1.0);

    // Lanes, cobbles, fields and yards, their edges frayed.
    let map = vec2(at.x, -at.y) / SPAN_M + 0.5;
    let inside = f32(all(abs(map - 0.5) < vec2(0.499)));
    let raw = inside * textureSampleLevel(worn_map, clamped, map, 0.0);
    let fray = 0.16 * (detail(at, 1.9, footprint) - 0.5) + 0.12 * (detail(at, 0.5, footprint) - 0.5);
    // Metres inside each, negative outside.
    let into = (raw + fray - 0.5) * 2.0 * REACH_M;
    let cobbles = smoothstep(-0.25, 0.35, into.g);
    // A margin of grass is left round every field.
    let soil = smoothstep(1.7, 2.4, into.b) * (1.0 - cobbles);
    let lane = smoothstep(-0.35, 0.45, into.r);
    // In a wide lane the grass holds on between the ruts.
    let middle = smoothstep(1.05, 1.35, into.r) * smoothstep(0.3, 0.7, detail(at, 2.7, footprint));
    let rut = smoothstep(0.15, 0.35, into.r) * (1.0 - smoothstep(0.65, 0.95, into.r));
    let trodden = smoothstep(-1.2, 1.6, into.a + 2.6 * (detail(at, 3.1, footprint) - 0.5));
    let path = max(lane * (1.0 - 0.8 * middle), 0.9 * trodden) * (1.0 - cobbles) * (1.0 - soil);
    let wild = 1.0 - max(max(cobbles, soil), path);
    // Earth and dung trodden over the paving, thickest round its rim.
    let dirt = cobbles * clamp(smoothstep(0.42, 0.78, detail(at, 5.3, footprint) * 0.7
        + detail(at, 1.4, footprint) * 0.3) * 0.75 + 0.8 * (1.0 - smoothstep(0.3, 2.8, into.g)), 0.0, 0.85);
    let paved = cobbles - dirt;
    let earth = path + dirt;
    // Flattened and muddied grass beside what is walked on.
    let verge = max(smoothstep(-2.6, 0.2, into.r), smoothstep(-2.8, 0.0, into.a)) * wild;

    let damp = made_of.b + 0.22 * (small - 0.5);
    let bank = smoothstep(0.72, 0.95, damp);
    let rock = wild * smoothstep(0.40, 0.62, made_of.g + 0.35 * (small - 0.5)
        + 0.25 * (detail(at, 4.3, footprint) - 0.5) + steep * 0.75);
    let woods = smoothstep(0.35, 0.65, made_of.r + 0.55 * (noise(at / 83.0) - 0.5) + 0.3 * (small - 0.5));
    let forest = (wild - rock) * woods;
    let gravel = max(wild - rock - forest, 0.0) * bank * smoothstep(0.35, 0.65, noise(at / 23.0));
    let open = max(wild - rock - forest - gravel, 0.0);

    // Snow lies first where it is let lie, and grass pokes through it.
    let poke = detail(at, 0.7, footprint) * 0.55 + detail(at, 4.0, footprint) * 0.45;
    let snow = smoothstep(0.0, 0.35, season.snow * 1.6 * made_of.a - 1.7 * (poke - 0.5) - 0.38
        - 0.45 * max(lane, cobbles) - 0.2 * trodden) * smoothstep(0.0, 0.1, season.snow);
    let far_woods = smoothstep(CANOPY_FROM_M, CANOPY_FULL_M, length(at)) * woods;

    var weights = array<f32, 8>(open, forest, soil, earth, rock, gravel, paved, 0.0);
    for (var k = 0; k < KINDS; k++) { weights[k] *= 1.0 - snow; }
    weights[SNOW] = snow;
    // The two that matter most; taking away the third keeps changes smooth.
    var first = 0;
    var second = 0;
    var a = -1.0;
    var b = -1.0;
    var c = 0.0;
    for (var k = 0; k < KINDS; k++) {
        let w = weights[k];
        if w > a {
            c = b;
            b = a;
            second = first;
            a = w;
            first = k;
        } else if w > b {
            c = b;
            b = w;
            second = k;
        } else if w > c {
            c = w;
        }
    }
    c = max(c, 0.0);
    let wa = max(a - c, 0.0001);
    let wb = max(b - c, 0.0);

    var grass = meadow(px, broad, patchy);
    grass = growth(grass, at, steep, made_of.b, footprint);
    // Lush and dark by the water, yellow and thin where feet go.
    grass = mix(grass, vec3(0.050, 0.092, 0.026) * mix(vec3(1.0), season.tint, 0.6),
                smoothstep(0.12, 0.6, damp) * 0.7);
    grass = mix(grass, vec3(0.175, 0.135, 0.065), verge * (0.35 + 0.4 * small));

    var sum: Sum;
    var kind = first;
    var share = wa / (wa + wb);
    for (var i = 0; i < 2; i++) {
        if share > 0.004 && far_woods < 0.999 {
            var colour = grass;
            switch kind {
                case 1: { colour = mix(vec3(0.060, 0.045, 0.022), vec3(0.052, 0.072, 0.022), small); }
                case 2: { colour = vec3(0.135, 0.082, 0.043) * (0.8 + 0.4 * small); }
                case 3: { colour = mix(vec3(0.150, 0.105, 0.062), vec3(0.265, 0.200, 0.120), detail(at, 5.0, footprint)); }
                case 4: { colour = mix(vec3(0.165, 0.148, 0.122), vec3(0.245, 0.205, 0.150), broad)
                            * (0.7 + 0.6 * detail(at, 17.0, footprint)); }
                case 5: { colour = vec3(0.180, 0.150, 0.110); }
                case 6: { colour = vec3(0.220, 0.185, 0.135) * (0.75 + 0.5 * detail(at, 4.0, footprint)); }
                case 7: { colour = vec3(0.60, 0.63, 0.69); }
                default: {}
            }
            lay(&sum, kind, px, colour, share);
        }
        kind = second;
        share = wb / (wa + wb);
    }

    var colour = sum.colour;
    var slope = sum.slope;
    var ao = sum.ao;
    var rough = max(sum.rough, 0.62);
    // Grass is rough whatever its scan says: no sheen on a meadow.
    rough = mix(rough, 0.93, open);

    // Dark wet earth at the water's edge.
    colour *= 1.0 - 0.45 * smoothstep(0.8, 1.0, damp) * (1.0 - snow);
    // Ruts are darker, the earth between them paler.
    colour *= 1.0 - 0.28 * rut * (1.0 - snow) * (1.0 - cobbles);
    // Trodden snow turns to slush.
    colour = mix(colour, vec3(0.20, 0.17, 0.14), snow * max(lane, 0.6 * trodden) * 0.55);

    // Large, soft differences of light, as in any real meadow.
    colour *= 0.88 + 0.24 * noise(at / 1490.0);
    colour *= clamp(1.0 + 0.22 * (lum(aerial) - 1.0), 0.8, 1.25);

    // Rain darkens everything; on bare earth it stands in puddles.
    let wet = season.wet * (1.0 - snow);
    colour *= 1.0 - (0.28 + 0.2 * (earth + soil)) * wet;
    rough = mix(rough, 0.74, wet * 0.6 * (1.0 - open));
    let hollow = detail(at, 2.3, footprint) * 0.7 + detail(at, 0.8, footprint) * 0.3 + 0.16 * rut;
    let puddle = smoothstep(0.72, 0.77, hollow) * earth * smoothstep(0.05, 0.5, wet);
    colour = mix(colour, vec3(0.045, 0.035, 0.025), puddle * 0.75);
    rough = mix(rough, 0.16, puddle);
    slope *= 1.0 - puddle;

    // Gullies and shoulders, so that far hills are not smooth domes.
    let remote = smoothstep(8.0, 30.0, footprint + 0.01 * length(at)) * smoothstep(0.01, 0.12, steep);
    var relief = vec2(0.0);
    if remote > 0.0 {
        let p = vec2(at.x, -at.y) / 210.0;
        let here = noise(p);
        relief = vec2(here - noise(p + vec2(0.3, 0.0)), here - noise(p + vec2(0.0, 0.3))) * 1.3 * remote;
        colour *= 1.0 + 0.45 * remote * (here - 0.5);
    }

    if far_woods > 0.0 {
        let trees = canopy(at, footprint);
        let white = season.snow * 0.45;
        colour = mix(colour, mix(trees.colour, vec3(0.6, 0.63, 0.68), white), far_woods);
        slope = mix(slope, vec2(trees.slope.x, -trees.slope.y), far_woods);
        rough = mix(rough, 0.95, far_woods);
        ao = mix(ao, 1.0, far_woods);
    }

    // Image x runs east and image y south, so relief points up along north.
    let fade = 1.0 - 0.75 * smoothstep(0.15, 1.5, footprint) * (1.0 - far_woods);
    let tilt = slope * fade + relief;
    let n = normalize(vec3(tilt, 1.0));
    let up = px.up;
    let east = normalize(vec3(1.0, 0.0, 0.0) - up * up.x);
    pbr.N = normalize(east * n.x + cross(up, east) * n.y + up * n.z);

    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = rough;
    pbr.material.metallic = 0.0;
    // Only standing water mirrors the sky; soaked ground just darkens.
    pbr.material.reflectance *= 1.0 - 0.7 * wet * (1.0 - puddle);
    pbr.diffuse_occlusion *= mix(ao, 1.0, smoothstep(0.1, 1.0, footprint));

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
