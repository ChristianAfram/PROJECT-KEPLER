// The ground and the water of the planet. From far off its pictures are finished
// (patch.rs); from near they say what the ground is like (near.rs) and it is
// drawn here.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};
import kepler_view::globe::air::{
    develop, grain, noise3, scatter, sun_way, sunlight, turned, Air, GROUND, SUN,
};

import kepler_view::globe::near::{
    crown, dulled, dune, framed, furrows, octaves, relief, seen, wave, wither, Dune, Relief, Tree, Wither, TWIGS,
};

import kepler_view::globe::tone::{hazed, shown};

struct Ground {
    // Shares of spring, summer, autumn and winter.
    season: vec4<f32>,
    // Which square: across, up, level, and 1 if it is to be drawn from near.
    square: vec4<u32>,
    // Kilometres: a texel, and the distances to a shore and to a river that
    // read one half.
    reading: vec4<f32>,
    // Along the square's sides on the ground.
    right: vec4<f32>,
    above: vec4<f32>,
    village: Likeness,
}

// Where the likeness of a village's land lies: its middle in kilometres and how much
// it counts, and east and north there.
struct Likeness {
    middle: vec4<f32>,
    east: vec4<f32>,
    north: vec4<f32>,
    // The light, the air and the eye of the village's picture, see sky::Seen.
    sun: vec4<f32>,
    sky: vec4<f32>,
    haze: vec4<f32>,
    grade: vec4<f32>,
    curve: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> ground: Ground;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var clamped: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var leans: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var climate: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var clouds: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var smoothly: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var fields: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var traits: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var waves: texture_3d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var wrapped: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var likeness: texture_2d<f32>;

// As in terrain/likeness.rs.
const LIKENESS_KM: f32 = 16.0;
// As in sky/air.wesl.
const VIGNETTE: f32 = 0.26;

struct Vertex {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vertex(in: Vertex) -> Out {
    let model = mesh_functions::get_world_from_local(in.instance);
    let world = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(in.position, 1.0));
    return Out(position_world_to_clip(world.xyz), world.xyz, in.uv);
}

// Where clouds stand, as in cloud.wesl.
const CLOUD_HEIGHT: f32 = 14.0;
// Texels along the pictures' sides, as in patch.rs and near.rs.
const TEXELS: f32 = 129.0;
const COARSE: f32 = 33.0;
// Squares are parted no further than this, as in cube.rs.
const DEEPEST: u32 = 9u;

// What a point of the ground is made of, before any light falls on it.
struct Look {
    base: vec3<f32>,
    normal: vec3<f32>,
    // How much of it is open water, and how that is ruffled.
    open: f32,
    bump: vec3<f32>,
    // How much of the sun and of the sky reaches it.
    sunned: f32,
    airy: f32,
}

// From far off the pictures are finished; only grain, snow and ice are added.
fn far_look(at: vec3<f32>, up: vec3<f32>, pixel: f32, colour: vec4<f32>, lean: vec4<f32>, warmth: vec4<f32>) -> Look {
    let water = smoothstep(0.3, 0.7, colour.a);
    let fine = grain(at, 9.0, pixel);
    let finer = grain(at, 1.1, pixel);

    var normal = normalize(up + (lean.rgb - 0.5));
    var base = colour.rgb;
    base *= mix(1.0 + 0.22 * fine + 0.2 * finer, 1.0, water);
    let year = wither(dot(warmth, ground.season), dot(warmth, vec4<f32>(0.25)));
    // Woods are the dark green of what is painted.
    let leafy = smoothstep(0.075, 0.040, dot(base, vec3<f32>(0.2126, 0.7152, 0.0722)));
    let bare = mix(dulled(base, 0.75 * year.grass), mix(base, TWIGS * 0.9, 0.85 * year.leaves * smoothstep(0.0, 9.0, dot(warmth, vec4<f32>(0.25)))), leafy);
    base = mix(base, bare, 1.0 - water);
    let bump = vec3<f32>(
        grain(at + vec3<f32>(31.0, 0.0, 0.0), 3.0, pixel),
        grain(at + vec3<f32>(0.0, 47.0, 0.0), 3.0, pixel),
        grain(at + vec3<f32>(0.0, 0.0, 59.0), 3.0, pixel),
    );
    normal = normalize(normal + (bump - up * dot(bump, up)) * 0.14 * (1.0 - water));

    // Snow by today's warmth; it holds less on steep sides.
    let warm = dot(warmth, ground.season);
    let steep = 1.0 - dot(normal, up);
    let ragged = grain(at, 34.0, pixel);
    // Close enough to see it, snow is blown off the crests and the steep faces
    // and stays in the hollows.
    let close = smoothstep(1.6, 0.6, pixel);
    let exposed = (lean.a - 0.5) * (1.0 - water) * close;
    let patchy = grain(at + vec3<f32>(13.0), 5.0, pixel);
    var lying = smoothstep(
        0.5,
        -4.5,
        warm + 4.0 * ragged + 3.0 * fine - 45.0 * steep + 15.0 * exposed + 4.0 * patchy * close,
    );
    lying *= 1.0 - 0.9 * close * smoothstep(0.035, 0.11, steep + 0.02 * patchy);
    let ice = smoothstep(-3.5, -9.0, warm + 7.0 * ragged + 3.0 * fine) * water;
    let snow = lying * (1.0 - water);
    let drifts = grain(at, 150.0, pixel);
    let folds = grain(at + vec3<f32>(71.0), 40.0, pixel);
    let white = vec3<f32>(0.66, 0.70, 0.76)
        * (1.0 + 0.09 * drifts + 0.08 * folds + 0.07 * fine + 0.06 * finer);
    // Ice and drifts have a shape of their own.
    let swells = vec3<f32>(
        noise3(at / 23.0),
        noise3(at / 23.0 + vec3<f32>(5.0)),
        noise3(at / 23.0 + vec3<f32>(11.0)),
    );
    let frozen = max(lying * (1.0 - water), smoothstep(-3.5, -9.0, warm) * water);
    normal = normalize(normal + (swells - up * dot(swells, up)) * 0.05 * frozen);
    base = mix(base, white, snow * 0.94);
    // Pack ice with dark leads between the floes.
    let lead = smoothstep(0.05, 0.0, abs(grain(at, 45.0, pixel)));
    base = mix(base, white * 0.86, ice * (1.0 - 0.6 * lead));
    let open = water * (1.0 - ice);
    return Look(base, normal, open, bump, 1.0, 1.0);
}

fn noise(at: vec3<f32>, first: f32, most: i32, pixel: f32) -> vec4<f32> {
    return octaves(waves, wrapped, at, first, most, pixel);
}

// A number pressed into 0..1 by near.rs.
fn eased(told: f32, half: f32) -> f32 {
    let v = told * 2.0 - 1.0;
    return v * half / max(1.0 - abs(v), 0.004);
}

// Water over a bed that shines through where it is shallow.
// Every level tells a shore at least this far off.
const TOLD_KM: f32 = 0.28;

// Shallow river water over sand, and what it carries out to sea.
const SILT: vec3<f32> = vec3<f32>(0.046, 0.076, 0.060);

fn sea_look(at: vec3<f32>, up: vec3<f32>, pixel: f32, metres: f32, off: f32, mouth: f32) -> Look {
    let bars = noise(at, 1.3, 5, pixel);
    // Sand bars lie along the shore.
    let rows = sin((off / 0.075 + 1.4 * bars.w) * 6.283) * exp(-off / 0.16) * seen(0.075, pixel);
    let deep = max(metres * (1.0 + 0.7 * bars.w) + 0.9 * rows * min(metres, 1.0), 0.0) + 9.0 * off + 2.6 * mouth;
    let weed = smoothstep(0.0, 0.34, noise(at + 7.0, 0.9, 7, pixel).w + 0.1 * bars.w);
    let bed = mix(vec3<f32>(0.33, 0.28, 0.18), vec3<f32>(0.035, 0.050, 0.028), 0.65 * weed);
    let through = exp(-deep * vec3<f32>(0.62, 0.21, 0.21));
    let mud = exp(-deep / 9.0) * (0.75 + bars.w);
    var body = mix(vec3<f32>(0.0040, 0.0150, 0.032), vec3<f32>(0.0065, 0.026, 0.038), exp(-deep / 120.0));
    body = mix(body, vec3<f32>(0.015, 0.041, 0.046), clamp(0.8 * mud, 0.0, 1.0));
    var base = mix(body, bed, through);
    // What a river brings hangs in the water off its mouth.
    base = mix(base, SILT, 0.9 * mouth);
    // Wind draws long streaks and dark cat's-paws over it.
    let paws = noise(at, 2.6, 6, pixel).w;
    base *= 1.0 + 0.22 * paws;
    // Breakers in the last fifty metres, and the wash on the sand.
    let swell = off / 0.024 + 1.2 * noise(at, 0.35, 3, pixel).w;
    let broken = smoothstep(-0.05, 0.25, noise(at + 3.0, 0.16, 4, pixel).w);
    let line = smoothstep(0.86, 0.99, sin(swell * 6.283)) * exp(-off / 0.030) * broken;
    let wash = smoothstep(0.007, 0.001, off) * (0.35 + 0.65 * broken);
    let foam = (1.0 - smoothstep(0.1, 0.5, mouth)) * max(line * seen(0.02, pixel), wash * clamp(0.006 / pixel, 0.0, 1.0));
    base = mix(base, vec3<f32>(0.62, 0.66, 0.66), 0.8 * foam);
    let ruffle = noise(at, 0.05, 4, pixel).xyz * 0.05 * 0.35 + noise(at, 0.8, 3, pixel).xyz * 0.8 * 0.05;
    return Look(base, up, 1.0 - foam, ruffle, 1.0, 1.0);
}

fn near_look(at: vec3<f32>, up: vec3<f32>, pixel: f32, long_pixel: f32, toward: vec3<f32>, place: vec2<f32>, colour: vec4<f32>, lean: vec4<f32>, warmth: vec4<f32>, told: vec4<f32>, kind: vec4<f32>, village: vec4<f32>, held: f32) -> Look {
    let shore = clamp(eased(told.r, ground.reading.y), -TOLD_KM, TOLD_KM);
    let river = eased(told.g, ground.reading.z);
    // Towards the sea a river widens.
    let nears = smoothstep(0.95 * TOLD_KM, 0.0, abs(shore));
    let half_wide = told.b * told.b * 0.4 * (1.0 + 1.7 * nears * nears);
    let sun = sun_way();
    // Within half a pixel of the shore it is both.
    let wet = smoothstep(0.6 * pixel, -0.6 * pixel, shore);
    let warm = dot(warmth, ground.season);
    let mean = dot(warmth, vec4<f32>(0.25));
    let ice = smoothstep(-3.5, -9.0, warm + 7.0 * noise(at, 34.0, 4, pixel).w) ;
    var sea: Look;
    if wet > 0.0 {
        let metres = lean.a * lean.a * 400.0;
        let spread = noise(at + 14.0, 0.35, 4, pixel).w;
        let plume = (river - half_wide * 0.6 + 0.05 * spread + 0.5 * min(shore, 0.0)) / (half_wide + 0.03);
        let mouth = smoothstep(1.0, 0.0, plume) * exp(min(shore, 0.0) / 0.13)
            * smoothstep(-0.95 * TOLD_KM, -0.4 * TOLD_KM, shore) * step(0.0005, half_wide);
        sea = sea_look(at, up, pixel, metres, max(-shore, 0.0), mouth);
        let lead = smoothstep(0.05, 0.0, abs(noise(at, 9.0, 5, pixel).w));
        sea.base = mix(sea.base, vec3<f32>(0.57, 0.60, 0.65) * (1.0 - 0.6 * lead), ice);
        sea.open *= 1.0 - ice;
        if wet >= 1.0 {
            return sea;
        }
    }

    // The shape of the land: the sim's, and hills where it says there are some.
    let v = lean.xyz * 2.0 - 1.0;
    let start = v * 0.25 / max(1.0 - length(v), 0.02) * 1.5;
    let damp = kind.b * 2.5;
    let green = smoothstep(0.25, 0.7, damp);
    let by_river = smoothstep(0.02, 0.8, river);
    let force = (0.10 + 0.12 * green + 1.1 * kind.r) * mix(0.2, 1.0, by_river) * mix(0.35, 1.0, smoothstep(0.0, TOLD_KM, shore));
    let dunes = (1.0 - held) * kind.g * smoothstep(0.08, TOLD_KM, shore) * smoothstep(0.1, 0.5, river);
    let hills = relief(waves, wrapped, at, up, start, force * (1.0 - 0.95 * dunes), green, pixel);
    var slope = hills.slope;
    let crest = hills.crest;
    let steep = length(slope);
    let rocky = kind.a;

    // Open ground: patches of many sizes, greener where water gathers.
    // On the level: what the long side of a pixel's print cannot show would be
    // drawn out into streaks.
    let broad = noise(at + 1.0, 2.1, 5, long_pixel);
    let small = noise(at + 2.0, 0.19, 6, long_pixel);
    let grey = dot(colour.rgb, vec3<f32>(0.3, 0.6, 0.1));
    var base = mix(vec3<f32>(grey), colour.rgb, 0.86 - 0.24 * green);
    base *= 0.88 + 0.30 * broad.w + mix(0.24, 0.42, smoothstep(0.003, 0.040, pixel)) * small.w;
    let parched = smoothstep(0.0, 0.5, broad.w + 0.5 * small.w + 0.35 * crest);
    base = mix(base, base * vec3<f32>(1.32, 1.10, 0.95), 0.75 * parched);
    let moist = clamp(-crest + 0.6 * broad.w, 0.0, 1.0) * green;
    base = mix(base, base * vec3<f32>(0.50, 0.72, 0.55), 0.8 * moist);
    let year = wither(warm, mean);
    base = dulled(base, 0.75 * year.grass);
    // Bare soil shows on crests, on slopes and in worn patches.
    let worn = noise(at + 5.0, 0.62, 7, long_pixel).w + 0.22 * crest + 0.5 * min(steep, 0.6);
    let bare = smoothstep(0.30, 0.46, worn) * (1.0 - 0.35 * green);
    base = mix(base, vec3<f32>(0.185, 0.130, 0.080) * (1.0 + 0.5 * small.w), 0.65 * bare * green);

    // Rock where it is steep, in beds and with scree below.
    let beds = noise(at * vec3<f32>(1.0, 2.6, 1.0), 0.5, 6, pixel).w;
    let rock = (1.0 - held) * smoothstep(0.24, 0.66, steep * (0.55 + 0.9 * rocky) + 0.10 * beds) * smoothstep(0.05, 0.4, rocky);
    let stone = mix(vec3<f32>(0.080, 0.069, 0.060), vec3<f32>(0.20, 0.172, 0.142), smoothstep(-0.75, 0.75, 0.7 * beds + 0.7 * crest));
    base = mix(base, stone * (1.0 + 0.4 * small.w), 0.92 * rock);

    // Dunes: one sharp crest each, across the wind, a lit side and a dark one.
    var sunlit = 1.0;
    if dunes > 0.01 {
        let wind = normalize(vec3<f32>(0.71, 0.62, 0.33));
        let veer = wave(waves, wrapped, at, 19.0).xyz;
        let blown = normalize(wind + 0.24 * veer - up * dot(wind + 0.24 * veer, up));
        let light = -dot(sun, blown) / max(dot(sun, up), 0.05);
        let size = 2.6;
        let share = clamp(size / (6.0 * pixel) - 1.0, 0.0, 1.0) * dunes;
        // Its line wavers as sand is blown faster here than there.
        let waver = wave(waves, wrapped, at + 3.0, 2.3).w * 0.30 + wave(waves, wrapped, at + 5.0, 0.8).w * 0.05;
        let way = furrows((at + blown * waver) / size, blown);
        let phase = fract(atan2(way.y, way.x) / 6.2831853);
        // Lower where two rows meet, and here and there only a swell.
        let high = smoothstep(0.35, 1.0, length(way)) * clamp(0.75 + 0.8 * wave(waves, wrapped, at + 9.0, 6.0).w, 0.25, 1.3);
        let form = dune(phase, max(high * share, 0.02), light);
        slope = mix(slope, slope * 0.3, dunes) + blown * form.rise;
        sunlit = 1.0 - form.shadow * smoothstep(0.02, 0.2, share);
        // Ripples too low to throw a shadow.
        let ripple = noise(at, 0.11, 3, pixel);
        slope -= (ripple.xyz - up * dot(ripple.xyz, up)) * 0.11 * 0.035 * dunes;
        let sand = mix(vec3<f32>(0.345, 0.205, 0.100), vec3<f32>(0.405, 0.255, 0.130), smoothstep(0.0, 0.7, form.tall * high))
            * (1.0 + 0.12 * broad.w);
        base = mix(base, sand, dunes);
    }

    // The level floor beside a river: old channels, reeds, gravel.
    let floor_wide = 0.1 + 5.0 * half_wide;
    let flat_floor = smoothstep(floor_wide, 0.45 * floor_wide, river) * step(0.0005, half_wide);
    let old = abs(noise(at + 9.0, 0.8, 4, pixel).w);
    let channel = smoothstep(0.055, 0.02, old) * flat_floor * seen(0.12, pixel);
    base = mix(base, vec3<f32>(0.042, 0.066, 0.024), 0.6 * channel * smoothstep(0.1, 0.3, damp));

    // Round a village that stands its own land shows through.
    base = mix(base, village.rgb * (1.0 + 0.10 * small.w), held);
    slope = mix(slope, start / 1.5, 0.95 * held);

    // Woods, with frayed edges, thickest in the hollows, thin on the rock.
    let fray = noise(at + 4.0, 0.5, 7, pixel);
    let riparian = 0.5 * smoothstep(0.10 + half_wide, 0.0, river) * step(0.0005, half_wide) * smoothstep(0.15, 0.4, damp);
    let kinds = noise(at + 6.0, 1.6, 7, pixel);
    let clumps = noise(at + 8.0, 0.11, 4, pixel);
    // None on the sand or in the water.
    let dry_land = smoothstep(0.05, 0.13, shore) * mix(1.0, smoothstep(0.0, 0.012, river - half_wide), clamp(half_wide / (2.0 * pixel) - 0.5, 0.0, 1.0));
    var stand = colour.a * 2.0 - 1.0 + 0.62 * fray.w + 0.40 * kinds.w + 0.22 * clumps.w - 0.26 * crest - 0.9 * rock
        - 0.35 * bare + riparian - 0.25 * channel - 3.0 * dunes - 1.5 * (1.0 - dry_land);
    stand = mix(stand, 2.4 * village.a - 1.2 + 0.25 * clumps.w - 1.5 * (1.0 - dry_land), held);
    // Here a wood ends at a line, there it thins out over half a kilometre.
    let thins = 0.04 + 0.34 * smoothstep(-0.15, 0.4, noise(at + 16.0, 4.3, 3, pixel).w);
    let sharp = thins * smoothstep(0.003, 0.02, pixel) + 0.03;
    var cover = smoothstep(-sharp, sharp, stand);
    // Scrub and young trees around it.
    let scrub = smoothstep(-0.65, 0.05, stand) * max(green, 0.25) * (1.0 - rock) * (1.0 - 0.95 * held);
    base = mix(base, mix(vec3<f32>(0.056, 0.066, 0.028), TWIGS, 0.8 * year.leaves) * (1.0 + 0.5 * small.w + 0.5 * clumps.w), 0.62 * scrub * (1.0 - 0.55 * year.leaves));
    let conifer = vec3<f32>(0.017, 0.029, 0.017);
    let broadleaf = mix(vec3<f32>(0.034, 0.050, 0.018), TWIGS, 0.9 * year.leaves);
    let jungle = vec3<f32>(0.018, 0.043, 0.015);
    var trees = mix(conifer, broadleaf, smoothstep(0.0, 12.0, mean + 8.0 * kinds.w + 3.0 * crest));
    trees = mix(trees, jungle, smoothstep(19.0, 24.0, mean));
    trees = mix(trees, village.rgb, held * smoothstep(0.4, 0.8, village.a));
    trees *= 1.0 + 0.30 * kinds.w + 0.75 * clumps.w;
    // The crowns of a wood make a rough skin that light rakes over.
    let skin = (clumps.xyz * 0.11 * 0.55 + small.xyz * 0.19 * 0.16);
    let sun_flat = sun - up * dot(sun, up);
    let long = 0.017 / max(dot(sun, up), 0.18);
    // Trees throw their shadow out over the open ground beside them.
    let sunward = stand + 0.62 * dot(fray.xyz, sun_flat) * long;
    let thrown = smoothstep(0.0, 0.06, sunward) * seen(0.03, pixel);
    var under = 0.7 * thrown;
    slope = mix(slope, slope * 0.8 - skin, cover);
    slope -= small.xyz * 0.19 * 0.10 * (1.0 - cover) * (1.0 - 0.85 * dunes) * (1.0 - held);
    // From near they stand up from the ground: single trees nineteen
    // metres apart, and further off groups of them.
    var faces = vec3<f32>(0.0, 0.0, 1.0);
    var stands = 0.0;
    let rim = clamp(pixel / 0.004, 0.10, 0.5);
    let to_eye = framed(toward, ground.right.xyz, ground.above.xyz, up);
    let to_sun = framed(sun, ground.right.xyz, ground.above.xyz, up);
    let singly = smoothstep(0.0055, 0.0030, pixel);
    let groups = smoothstep(0.028, 0.015, pixel) * (1.0 - singly);
    if singly + groups > 0.0 && dunes < 0.5 {
        let units = 160.0 * f32(1u << (DEEPEST - ground.square.z)) * select(0.5, 1.0, singly > 0.0);
        // Crowns are lumps of leaves, no two alike.
        let leaf = wave(waves, wrapped, at, 0.0065) * seen(0.0065, pixel);
        let q = (vec2<f32>(ground.square.xy) + place) * units + 0.07 * leaf.xy;
        // Shrubs and tussocks between them, too low for a shadow of their own.
        let low = singly * smoothstep(0.0034, 0.0018, pixel) * dry_land * smoothstep(0.1, 0.4, damp) * (1.0 - 0.7 * rock);
        if low > 0.0 {
            let tuft = crown(q * 3.0, to_eye, 0.45 + 0.35 * scrub, 0.5);
            let lit = 0.62 + 0.75 * max(dot(normalize(tuft.faces + vec3<f32>(0.0, 0.0, 0.5)), to_sun), 0.0);
            base *= mix(1.0, lit * mix(0.62, 1.15, tuft.tint), 0.75 * low * tuft.cover);
        }
        // In a wood they close; bushes and lone trees are strewn over the open.
        let strewn = (0.03 + 0.30 * scrub + 0.10 * smoothstep(0.1, 0.5, small.w)) * smoothstep(0.12, 0.45, damp) * (1.0 - rock) * dry_land * (1.0 - held);
        let dense = clamp(max(0.97 * smoothstep(-0.12, 0.10, stand), strewn), 0.0, 1.0);
        let tree = crown(q, to_eye, dense, rim);
        let other = crown(q, to_sun, dense, 0.35);
        stands = max(singly, groups);
        cover = mix(cover, max(tree.cover, 0.55 * smoothstep(0.0, 0.3, stand)), stands);
        under = mix(under, 0.75 * other.cover, stands);
        // Light goes some way through leaves.
        faces = normalize(mix(vec3<f32>(0.0, 0.0, 1.0), tree.faces + 0.55 * to_sun + 0.40 * leaf.xyz, stands * tree.cover));
        // Each its own green, lighter at the top, dark where it meets the next.
        let own = mix(vec3<f32>(0.80, 0.86, 0.85), mix(vec3<f32>(1.45, 1.28, 1.05), vec3<f32>(1.15), year.leaves), tree.tint * tree.tint);
        let inner = mix(0.55, 1.20, smoothstep(-0.1, 0.9, tree.faces.z)) * mix(0.45, 1.0, tree.cover) * (1.0 + 0.45 * leaf.w);
        // The village's camera sees them through more air, and flatter.
        let lump = mix(1.5 * own * inner, 1.1 * mix(vec3<f32>(1.0), own * inner, 0.6), held);
        trees = mix(trees, trees * lump, stands);
    }
    base = mix(base, trees, cover);
    var sunned = sunlit * (1.0 - under * (1.0 - cover));

    // Snow by today's warmth: it stays in the hollows and leaves the crests and
    // the steep faces.
    let drifts = noise(at + 11.0, 3.4, 7, pixel).w;
    // Thin at its edges, and none of it left in a mild week.
    var lying = smoothstep(1.2, -4.6, warm + 4.0 * drifts + 3.0 * small.w + 4.0 * crest + 9.0 * steep);
    lying *= 1.0 - 0.92 * smoothstep(0.42, 0.62, steep + 0.14 * beds);
    lying *= (1.0 - 0.72 * cover) * (1.0 - held);
    let white = vec3<f32>(0.66, 0.70, 0.76) * (1.0 + 0.10 * drifts + 0.06 * small.w);
    base = mix(base, white, 0.95 * lying);

    // A beach, here broad, there hardly one, wet where the waves reach.
    let wide = 0.012 + 0.16 * smoothstep(-0.25, 0.55, noise(at + 12.0, 3.1, 4, pixel).w) * (1.0 - rocky);
    let edge = shore + 0.022 * noise(at + 13.0, 0.13, 4, pixel).w;
    let beach = smoothstep(wide, 0.65 * wide, edge) * clamp(wide / pixel, 0.0, 1.0);
    if beach > 0.0 {
        var sand = mix(vec3<f32>(0.24, 0.205, 0.155), vec3<f32>(0.40, 0.325, 0.215), smoothstep(-3.0, 9.0, mean));
        sand = mix(sand, stone, 0.8 * smoothstep(0.1, 0.5, rocky + 0.6 * steep));
        sand *= 1.0 + 0.25 * small.w - 0.42 * smoothstep(0.016, 0.004, shore);
        base = mix(base, sand, 0.95 * beach * (1.0 - 0.6 * lying));
        slope *= 1.0 - 0.7 * beach;
        sunned = mix(sunned, 1.0, 0.6 * beach);
    }

    // The river: its width changes, gravel and sand lie in its bends.
    var open = 0.0;
    if half_wide > 0.0005 {
        let swell = noise(at + 14.0, 0.7, 4, pixel).w;
        let off = river + half_wide * 0.45 * swell;
        // Now on the one side, now on the other.
        let bend = noise(at + 15.0, 1.1, 3, pixel).w + 0.4 * noise(at + 15.0, 0.12, 4, pixel).w;
        let bar = smoothstep(0.12, 0.34, bend * (told.a * 2.0 - 1.0) * 2.2) * smoothstep(0.004, 0.012, half_wide) * smoothstep(0.10, 0.95 * TOLD_KM, shore);
        let strand = smoothstep(0.012 + 0.7 * half_wide, 0.0, off) * clamp(half_wide / (2.0 * pixel) - 0.5, 0.0, 1.0)
            * clamp(0.30 + 1.8 * noise(at + 18.0, 0.33, 4, pixel).w + bar, 0.0, 1.0);
        base = mix(base, vec3<f32>(0.255, 0.215, 0.150) * (1.0 + 0.3 * small.w), strand * (1.0 - 0.9 * held) * mix(0.45, 0.95, bar) * (1.0 - 0.5 * cover) * (1.0 - lying));
        // Never thinner than a pixel, but fainter for it.
        let thick = max(half_wide, 0.55 * pixel);
        let firm = mix(0.30, 1.0, min(half_wide / thick, 1.0));
        let line = off + half_wide - thick + bar * 0.9 * half_wide;
        let stream = smoothstep(0.5 * pixel, -0.5 * pixel, line) * firm;
        let depth = clamp(-off / max(half_wide, 1e-4), 0.0, 1.0);
        var tint = mix(vec3<f32>(0.115, 0.105, 0.062), vec3<f32>(0.016, 0.031, 0.030), smoothstep(0.05, 0.85, depth + 0.35 * swell - 0.5 * bar));
        tint = mix(tint, vec3<f32>(0.075, 0.070, 0.042), 0.6 * smoothstep(0.6, 0.15, damp));
        let by_sea = smoothstep(0.26, 0.0, shore + 0.04 * swell * smoothstep(0.0, 0.1, shore));
        // From far off only its dark middle is seen, between trees.
        tint = mix(vec3<f32>(0.017, 0.032, 0.030), tint, clamp(half_wide / (2.0 * pixel) - 0.5, 0.0, 1.0));
        // Where it meets the sea both are one water.
        tint = mix(tint, SILT, 0.9 * by_sea);
        // Smooth reaches mirror the sky, ruffled ones less.
        tint += vec3<f32>(0.012, 0.018, 0.024) * min(half_wide / thick, 1.0) * smoothstep(-0.2, 0.4, noise(at + 17.0, 0.09, 4, pixel).w + 0.4 * swell) * (1.0 - by_sea);
        let frozen = smoothstep(-4.0, -9.0, warm);
        base = mix(base, mix(tint, white * 0.8, frozen), stream);
        open = mix(0.35 + 0.35 * clamp(half_wide / (2.0 * pixel) - 0.5, 0.0, 1.0), 1.0, by_sea) * stream * (1.0 - frozen);
        slope *= 1.0 - stream;
        sunned = mix(sunned, 1.0, stream);
    }

    // Hollows see less of the sky.
    let airy = clamp(1.0 + 0.45 * (1.0 - held) * crest * smoothstep(0.02, 0.35, steep), 0.6, 1.2) * (1.0 - 0.35 * under * (1.0 - cover));
    var normal = normalize(up - slope);
    let stood = stands * cover * (1.0 - lying) * (1.0 - min(1.4 * open, 1.0));
    normal = normalize(mix(normal, ground.right.xyz * faces.x + ground.above.xyz * faces.y + up * faces.z, stood));
    let ruffle = noise(at, 0.12, 3, pixel).xyz * 0.12 * 0.3;
    var land = Look(base, normal, open, ruffle, sunned, airy);
    if wet > 0.0 {
        land.base = mix(land.base, sea.base, wet);
        land.normal = normalize(mix(land.normal, up, wet));
        land.open = mix(land.open, sea.open, wet);
        land.sunned = mix(land.sunned, 1.0, wet);
        land.airy = mix(land.airy, 1.0, wet);
    }
    return land;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let colour = textureSample(albedo, clamped, in.uv);
    let lean = textureSample(leans, clamped, in.uv);
    let is_near = ground.square.w == 1u;
    // The pictures of what changes slowly are smaller from near.
    let place = (in.uv * TEXELS - 0.5) / (TEXELS - 1.0);
    let coarse = (place * (COARSE - 1.0) + 0.5) / COARSE;
    let warmth = textureSample(climate, clamped, select(in.uv, coarse, is_near)) * 80.0 - 40.0;
    let told = textureSample(fields, clamped, in.uv);
    let kind = textureSample(traits, clamped, coarse);
    let from_village = in.world - ground.village.middle.xyz;
    let laid = vec2<f32>(dot(from_village, ground.village.east.xyz), -dot(from_village, ground.village.north.xyz)) / LIKENESS_KM;
    let village = textureSample(likeness, clamped, laid + 0.5);
    let held = ground.village.middle.w * smoothstep(0.49, 0.36, length(laid)) * step(length(from_village), LIKENESS_KM);
    let up = normalize(in.world);
    let sun = sun_way();
    let eye = in.world - view.world_position;
    let off = length(eye);
    let view_way = eye / off;
    // Kilometres a pixel covers on the ground.
    let pixel = max(length(fwidth(in.world)) * 0.7, 1e-4);
    var look: Look;
    if is_near {
        // Ground seen at a slant is squeezed one way only: what lies across it
        // still shows.
        let foot = vec2<f32>(length(dpdx(in.world)), length(dpdy(in.world)));
        let narrow = max(0.8 * sqrt(foot.x * foot.y), 1e-4);
        let wide = max(0.45 * max(foot.x, foot.y), narrow);
        look = near_look(in.world, up, narrow, wide, -view_way, place, colour, lean, warmth, told, kind, village, held);
    } else {
        look = far_look(in.world, up, pixel, colour, lean, warmth);
    }
    let base = look.base;
    let normal = look.normal;
    let open = look.open;
    let bump = look.bump;

    let noon = dot(up, sun);
    // The shadow lies where the sun would pass through the clouds.
    let behind = up * GROUND + sun * (CLOUD_HEIGHT / max(noon, 0.25));
    let cover = textureSample(clouds, smoothly, turned(normalize(behind), globals.time)).r;
    let shade = 1.0 - 0.55 * cover * smoothstep(20.0, 60.0, length(view.world_position) - GROUND);
    let direct = sunlight(up * (GROUND + 0.5)) * SUN * shade;
    let sky = vec3<f32>(0.14, 0.18, 0.27) * smoothstep(-0.18, 0.35, noon) * (0.7 + 0.3 * shade);
    // From near a low sun rakes over the land; the sky and the ground about give back
    // most of what a slope turned away would lose.
    let rake = select(0.0, 0.55 * smoothstep(0.65, 0.2, noon), is_near);
    let towards = max(mix(dot(normal, sun), noon, rake), 0.0) * smoothstep(-0.05, 0.08, noon);
    var light = base * (direct * towards * 0.82 * look.sunned + sky * look.airy);
    // The night side by moon and stars, so that the lands are still there.
    light += base * vec3<f32>(0.0035, 0.005, 0.009);

    if open > 0.0 {
        // A sea rough with waves: the sun's picture is a broad bright patch.
        let swell = vec3<f32>(
            noise3(in.world / 37.0),
            noise3(in.world / 37.0 + vec3<f32>(9.0)),
            noise3(in.world / 37.0 + vec3<f32>(21.0)),
        ) * 0.035 + bump * 0.05;
        let face = normalize(up + swell - up * dot(swell, up));
        let half = normalize(sun - view_way);
        let rough = 0.24 + 0.09 * grain(in.world, 130.0, pixel) + 0.05 * grain(in.world, 17.0, pixel);
        let a2 = rough * rough * rough * rough;
        let nh = max(dot(face, half), 0.0);
        let spread = nh * nh * (a2 - 1.0) + 1.0;
        let lobe = a2 / (3.14159 * spread * spread);
        let nv = max(dot(face, -view_way), 0.05);
        let mirror = 0.02 + 0.98 * pow(1.0 - max(dot(half, -view_way), 0.0), 5.0);
        let glint = direct * lobe * mirror / (4.0 * nv) * smoothstep(0.0, 0.1, noon);
        let back = 0.02 + 0.55 * pow(1.0 - max(dot(up, -view_way), 0.0), 5.0);
        light += (min(glint, vec3<f32>(1.7)) * 0.75 + sky * back * 1.3) * open;
    }

    let air: Air = scatter(view.world_position, view_way, off);
    let seen = light * air.through + air.light;
    var picture = develop(seen, in.position.xy);
    let there = ground.village;
    if there.sun.a > 0.0 {
        // The same ground as the village's camera sees it.
        var lit = base * (there.sun.rgb * towards * look.sunned + there.sky.rgb * look.airy);
        // Water has the sky in it.
        lit = mix(lit, there.haze.rgb * vec3<f32>(0.18, 0.26, 0.29) + 0.35 * lit, 0.75 * open);
        let eye_m = (length(view.world_position) - GROUND) * 1000.0 - there.grade.y;
        let at_m = (length(in.world) - GROUND) * 1000.0 - there.grade.y;
        lit = mix(lit, there.haze.rgb, hazed(eye_m, at_m, off * 1000.0, there.grade.x, there.haze.a));
        // Its lens is darker at the corners, as in sky/air.wesl.
        let corner = (in.position.xy - view.viewport.xy) / view.viewport.zw * 2.0 - 1.0;
        let off_axis = 0.5 * dot(corner, corner);
        lit *= 1.0 - VIGNETTE * off_axis * off_axis;
        picture = mix(picture, shown(lit, there.sky.a, there.curve.xyz), there.sun.a);
    }
    return vec4<f32>(picture, 1.0);
}
