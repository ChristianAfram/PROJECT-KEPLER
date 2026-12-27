// The ground: scans for relief and grain, coloured from our own palette and
// blended by what the valley is made of, the season and the weather. At most two
// scans are read per pixel. See scans/mod.rs for the inputs, and scans/biome.rs
// for what each homeland puts in the table read here.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import kepler_view::scans::meadow::{
    hash, noise, sloped, detail, lum, breadth, patches, turned, meadow, growth, turf,
    AERIAL_LAYER, AERIAL_MEAN, NEAR_REPEAT_M, WIDE_REPEAT_M,
};

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32, plain: f32, leafless: f32 }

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
const ALT: i32 = 8;
const KINDS: i32 = 9;
// Lands, as in scans/biome.rs.
const VALLEY: i32 = 0;
const DESERT: i32 = 1;
const WOODS: i32 = 2;
const FELLS: i32 = 3;
// Layers from here on are of the land's own set.
const OWN: i32 = 100;

struct Homeland {
    scan: array<vec4<f32>, 9>,
    mean: array<vec4<f32>, 9>,
    first: array<vec4<f32>, 9>,
    second: array<vec4<f32>, 9>,
    verge: vec4<f32>,
    land: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(107) var<uniform> home: Homeland;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var own_colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var own_normals: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var own_arms: texture_2d_array<f32>;

// Beyond these distances from the village the woods are drawn as a canopy, but
// whoever stands in them sees their floor.
const CANOPY_FROM_M: f32 = 1100.0;
const CANOPY_FULL_M: f32 = 2400.0;
const FLOOR_FROM_M: f32 = 180.0;
const FLOOR_TO_M: f32 = 550.0;
const CROWN_M: f32 = 13.0;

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
    let scan_of = home.scan[kind];
    let layer = i32(scan_of.x);
    let s = 1.0 / scan_of.y;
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
    let main = uv + select(off_b, off_a, f < 0.5);
    var scan: vec3<f32>;
    var arm: vec3<f32>;
    var n: vec3<f32>;
    if layer >= OWN {
        let a = textureSampleGrad(own_colours, repeat, uv + off_a, layer - OWN, dx, dy).rgb;
        let b = textureSampleGrad(own_colours, repeat, uv + off_b, layer - OWN, dx, dy).rgb;
        scan = mix(a, b, f);
        arm = textureSampleGrad(own_arms, repeat, main, layer - OWN, dx, dy).rgb;
        n = textureSampleGrad(own_normals, repeat, main, layer - OWN, dx, dy).xyz * 2.0 - 1.0;
    } else {
        let a = textureSampleGrad(colours, repeat, uv + off_a, layer, dx, dy).rgb;
        let b = textureSampleGrad(colours, repeat, uv + off_b, layer, dx, dy).rgb;
        scan = mix(a, b, f);
        arm = textureSampleGrad(arms, repeat, main, layer, dx, dy).rgb;
        n = textureSampleGrad(normals, repeat, main, layer, dx, dy).xyz * 2.0 - 1.0;
    }
    let mean = home.mean[kind].rgb;
    let grain = mix(vec3(lum(scan) / lum(mean)), scan / mean, scan_of.w);
    (*sum).colour += target_colour * grain * share;
    (*sum).slope += n.xy / max(n.z, 0.3) * scan_of.z * share;
    (*sum).ao += arm.r * share;
    (*sum).rough += arm.g * share;
}

struct Canopy { colour: vec3<f32>, slope: vec2<f32> }

// The woods seen from far off: crowns side by side with shade between them.
fn canopy(at: vec2<f32>, footprint: f32) -> Canopy {
    let seen = 1.0 - smoothstep(0.25, 0.8, footprint / CROWN_M);
    let fir = smoothstep(0.42, 0.62, noise(at / 260.0 + 66.0) + home.land.y);
    let broad = mix(vec3(0.052, 0.082, 0.022) * mix(vec3(1.0), season.tint, 0.8),
                    vec3(0.066, 0.054, 0.041), season.leafless);
    var colour = mix(broad, vec3(0.018, 0.038, 0.020), fir);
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

struct Waves { slope: vec2<f32>, tone: f32 }

// Ridges lying across the wind, gentle to windward and steep in the lee: dunes,
// and drifts of snow. `rise` is their height over their length. The slope is
// east and north; the tone -1..1 is darker in the lee.
fn ridges(at: vec2<f32>, metres: f32, rise: f32, footprint: f32) -> Waves {
    let seen = 1.0 - smoothstep(0.12, 0.4, footprint / metres);
    if seen <= 0.0 { return Waves(vec2(0.0), 0.0); }
    let wind = vec2(0.86, 0.51);
    let warp = 1.3 * noise(at / (metres * 1.7)) + 0.5 * noise(at / (metres * 0.6));
    let p = fract(dot(at, wind) / metres + warp);
    // Up to the crest at 0.66, then down the slip face.
    let up = smoothstep(0.0, 0.22, p) * (1.0 - smoothstep(0.60, 0.70, p));
    let down = smoothstep(0.64, 0.72, p) * (1.0 - smoothstep(0.86, 1.0, p));
    let height = noise(at / (metres * 2.3) + 41.0);
    let steepness = (up * 1.5 - down * 3.0) * rise * (0.3 + 1.4 * height) * seen;
    // Image x runs east, north is -z.
    let slope = -steepness * vec2(wind.x, -wind.y);
    return Waves(slope, (up * smoothstep(0.15, 0.66, p) * 0.35 - down) * seen * height);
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
    let broad = breadth(at);
    let small = detail(at, 37.0, footprint) * 0.6 + detail(at, 9.0, footprint) * 0.4;
    // Each gone before its own repeat could show.
    let aerial = mix(textureSample(colours, repeat, at / NEAR_REPEAT_M, AERIAL_LAYER).rgb / AERIAL_MEAN,
                     vec3(1.0), smoothstep(1.0, 5.0, footprint));
    let wide_aerial = textureSample(colours, repeat, turned(at) / WIDE_REPEAT_M, AERIAL_LAYER).rgb / AERIAL_MEAN;
    let patchy = patches(aerial, wide_aerial, broad);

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

    let land = i32(home.land.x);
    let damp = made_of.b + 0.22 * (small - 0.5);
    let bank = smoothstep(0.72, 0.95, damp);
    var rock = wild * smoothstep(0.40, 0.62, made_of.g + 0.35 * (small - 0.5)
        + 0.25 * (detail(at, 4.3, footprint) - 0.5) + steep * 0.75);
    // Bare rock breaks through the heath, away from the grazed ground.
    var outcrop = 0.0;
    if land == FELLS {
        // In clusters, on some ridges and not on others.
        let stony = smoothstep(0.45, 0.75, noise(at / 430.0 + 71.0));
        outcrop = smoothstep(0.66, 0.72, noise(at / 37.0 + 2.0) * 0.6 + detail(at, 8.0, footprint) * 0.4
            + 0.1 * (stony - 0.6)) * stony
            * smoothstep(150.0, 300.0, length(at)) * wild * (1.0 - bank);
        rock = max(rock, outcrop * 0.85);
    }
    // In the desert the first weight is how bare the land is, and its edge is
    // where the water stops.
    var woods = smoothstep(0.35, 0.65, made_of.r + 0.55 * (noise(at / 83.0) - 0.5) + 0.3 * (small - 0.5));
    if land == DESERT {
        woods = smoothstep(0.44, 0.56, made_of.r + 0.22 * (detail(at, 9.0, footprint) - 0.5)
            + 0.14 * (detail(at, 2.2, footprint) - 0.5));
    }
    var forest = (wild - rock) * woods;
    let gravel = max(wild - rock - forest, 0.0) * bank * smoothstep(0.35, 0.65, noise(at / 23.0));
    var open = max(wild - rock - forest - gravel, 0.0);
    var alt = 0.0;
    switch land {
        case 1: {
            // Sand seas among the gravel plains.
            // Drawn out along the wind, their edges soft.
            let drawn = vec2(at.x * 0.86 + at.y * 0.51, (at.y * 0.86 - at.x * 0.51) * 2.2);
            // Sand drifts out over the gravel for hundreds of metres, in streaks.
            let streaks = noise(vec2(drawn.x / 700.0, drawn.y / 230.0) + 3.0);
            let dunes = smoothstep(0.24, 0.80, noise(drawn / 3100.0 + 8.0) * 0.66 + noise(drawn / 900.0) * 0.17
                + streaks * 0.17 + 0.10 * (detail(at, 90.0, footprint) - 0.5));
            alt = forest * dunes;
            forest -= alt;
        }
        case 2: {
            let moss = smoothstep(0.46, 0.60, noise(at / 27.0 + 15.0) * 0.6 + detail(at, 6.0, footprint) * 0.4);
            alt = forest * moss;
            forest -= alt;
        }
        case 3: {
            let scree = smoothstep(0.62, 0.76, noise(at / 520.0 + 31.0) * 0.5 + noise(at / 143.0) * 0.2
                + detail(at, 19.0, footprint) * 0.3 + steep * 1.3) * smoothstep(120.0, 320.0, length(at));
            alt = (open + rock) * scree * 0.9;
            open -= open * scree * 0.9;
            rock -= rock * scree * 0.9;
        }
        default: {}
    }

    // Snow lies first where it is let lie, and grass pokes through it.
    let poke = detail(at, 0.7, footprint) * 0.55 + detail(at, 4.0, footprint) * 0.45;
    var lies = season.snow * 1.6 * made_of.a - 1.7 * (poke - 0.5) - 0.38
        - 0.45 * max(lane, cobbles) - 0.2 * trodden;
    // The wind heaps it in the hollows and strips the rocks and the ridges.
    if land == FELLS {
        lies += 0.9 * (noise(vec2(at.x * 0.86 + at.y * 0.51, (at.y * 0.86 - at.x * 0.51) * 3.0) / 67.0) - 0.45)
            + 0.55 * season.snow - 1.7 * outcrop;
        // Swept bare where the wind gets at it.
        lies -= 1.5 * smoothstep(0.70, 0.84, noise(vec2(at.x * 0.86 + at.y * 0.51,
            (at.y * 0.86 - at.x * 0.51) * 2.5) / 190.0 + 9.0)) * smoothstep(150.0, 350.0, length(at));
    }
    let snow = smoothstep(0.0, 0.35, lies) * smoothstep(0.0, 0.1, season.snow);
    // Where the first weight is bareness, there are no far woods to paint.
    let far_woods = select(1.0, 0.0, land == DESERT)
        * smoothstep(CANOPY_FROM_M, CANOPY_FULL_M, length(at)) * woods
        * smoothstep(FLOOR_FROM_M, FLOOR_TO_M, distance(view.world_position, world));

    var weights = array<f32, 9>(open, forest, soil, earth, rock, gravel, paved, 0.0, alt);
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

    var grass = meadow(at, footprint, broad, patchy, season.tint, season.dry, season.plain);
    if land == VALLEY || land == WOODS {
        grass = growth(grass, at, steep, made_of.b, footprint, season.tint);
    }
    grass = turf(land, grass, at, footprint);
    // Lush and dark by the water, yellow and thin where feet go.
    grass = mix(grass, vec3(0.050, 0.092, 0.026) * mix(vec3(1.0), season.tint, 0.6),
                smoothstep(0.12, 0.6, damp) * 0.7);
    grass = mix(grass, home.verge.rgb, verge * (0.35 + 0.4 * small));

    var sum: Sum;
    var kind = first;
    var share = wa / (wa + wb);
    for (var i = 0; i < 2; i++) {
        if share > 0.004 && far_woods < 0.999 {
            var colour = grass;
            let first = home.first[kind].rgb;
            let second = home.second[kind].rgb;
            switch kind {
                case 1: {
                    var tone = small;
                    // Washes and darker stony tracts run across the plain.
                    if land == DESERT {
                        tone = 0.45 * small + 0.55 * smoothstep(0.3, 0.7, noise(vec2(at.x * 0.6 - at.y * 0.8,
                            (at.x * 0.8 + at.y * 0.6) * 3.0) / 780.0));
                    }
                    colour = mix(first, second, tone);
                }
                case 2: { colour = first * (0.8 + 0.4 * small); }
                case 3: { colour = mix(first, second, detail(at, 5.0, footprint)); }
                case 4: {
                    colour = mix(first, second, broad) * (0.7 + 0.6 * detail(at, 17.0, footprint));
                    // Beds of stone, one above the other.
                    if land == DESERT {
                        colour = mix(first, second, smoothstep(0.3, 0.7, noise(vec2(px.y / 9.0, broad * 3.0))))
                            * (0.8 + 0.4 * detail(at, 17.0, footprint));
                    }
                }
                case 5, 7: { colour = first; }
                case 6: { colour = first * (0.75 + 0.5 * detail(at, 4.0, footprint)); }
                case 8: { colour = mix(first, second, smoothstep(0.3, 0.7, small)) * (0.85 + 0.3 * broad); }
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

    // Tussocks and dips, for the low sun to rake over.
    if open > 0.05 && season.plain < 0.5 {
        for (var i = 0; i < 2; i++) {
            let metres = select(9.7, 2.1, i == 0);
            let seen = open * (1.0 - snow) * (1.0 - smoothstep(0.2, 0.6, footprint / metres));
            if seen <= 0.0 { continue; }
            let lump = sloped(vec2(at.x * 0.8 - at.y * 0.6, at.x * 0.6 + at.y * 0.8) / metres + 7.0);
            let back = vec2(lump.y * 0.8 + lump.z * 0.6, lump.z * 0.8 - lump.y * 0.6);
            relief += vec2(-back.x, back.y) * select(0.05, 0.11, i == 0) * seen;
            colour *= 1.0 + 0.30 * (lump.x - 0.5) * seen;
        }
    }

    if far_woods > 0.0 {
        let trees = canopy(at, footprint);
        let white = season.snow * 0.45;
        colour = mix(colour, mix(trees.colour, vec3(0.6, 0.63, 0.68), white), far_woods);
        slope = mix(slope, vec2(trees.slope.x, -trees.slope.y), far_woods);
        rough = mix(rough, 0.95, far_woods);
        ao = mix(ao, 1.0, far_woods);
    }

    // Dunes in light and shade, and snow shaped by the wind.
    if land == DESERT && alt > 0.01 {
        let big = ridges(at, 210.0, 0.23, footprint);
        let little = ridges(at, 34.0, 0.06, footprint);
        let sand = alt / max(wild, 0.001);
        // Ripples a stride apart, seen only from close by.
        let fine = ridges(at, 1.3, 0.07, footprint);
        relief += (big.slope + little.slope + fine.slope) * sand;
        colour *= 1.0 + (0.30 * big.tone + 0.09 * little.tone) * sand;
    }
    if land == FELLS && snow > 0.01 {
        let drift = ridges(at, 21.0, 0.045, footprint);
        let ripple = ridges(at, 4.3, 0.035, footprint);
        relief += (drift.slope + ripple.slope) * snow;
        // Old hard snow is greyer and bluer than the fresh in its lee.
        colour *= 1.0 + snow * (0.09 * drift.tone + 0.14 * (noise(at / 39.0) - 0.5));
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
