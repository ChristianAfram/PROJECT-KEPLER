// Streets, yards, parks, fields and sidings; see paving.rs for the inputs. Grass
// and grain are those of the ground they lie on (scans/meadow.wesl).

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};
@if(!PREPASS_PIPELINE)
import kepler_view::scans::meadow::{
    hash, noise, detail, breadth, patches, turned, meadow, turf,
    AERIAL_LAYER, AERIAL_MEAN, NEAR_REPEAT_M, WIDE_REPEAT_M,
};

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32, plain: f32 }
struct Hour { dark: f32, awake: f32, autumn: f32, bare: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Season;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> hour: Hour;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var normals: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<uniform> land: vec4<f32>;

// Colour, and kind, lamps and share in one, see paving.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var<storage, read> looks: array<vec4<f32>>;

// As in paving.rs.
const KIND_STEP: f32 = 200.0;
const EARTH = 0;
const COBBLES = 1;
const TAR = 2;
const YARD = 3;
const GRASS = 4;
const FIELD = 5;
const RAIL = 6;
const STONE = 7;
const WORKS = 8;

// Layers of the ground scans, as in scripts/textures.py.
const SOIL_SCAN = 4;
const PATH_SCAN = 5;
const GRAVEL_SCAN = 7;
const COBBLE_SCAN = 9;

const PULL: f32 = 0.0009;
// Beyond this trees are no longer pieces of their own, metres; as in view.rs.
const TREES_M = vec2<f32>(1950.0, 2250.0);
const LAMPS_M: f32 = 26.0;
const LAMPLIGHT: vec3<f32> = vec3(1.0, 0.56, 0.20);

// The look of a corner or a point, by its second uv.
fn look_of(instance: u32, which: f32) -> vec4<f32> {
    return looks[mesh_functions::get_tag(instance) + u32(which + 0.5)];
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    let v = decompress_vertex(packed, packed.instance_index);
    var out: VertexOutput;
    let world = v.position;
    var shown = world;
    let is_way = v.uv_b.y > 0.0;
    @if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS || MOTION_VECTOR_PREPASS) {
        // Ways over yards, and fields under both.
        let kind = i32(look_of(packed.instance_index, v.uv_b.x).w / KIND_STEP);
        let pull = PULL * select(select(1.0, 0.7, kind == FIELD), 1.15, is_way);
        shown = mix(world, view.world_position, pull);
    }
    out.position = position_world_to_clip(shown);
    out.world_position = vec4(world, 1.0);
    out.uv = v.uv;
    out.uv_b = v.uv_b;
    @if(!PREPASS_PIPELINE) {
        out.world_normal = vec3(0.0, 1.0, 0.0);
    }
    @if(PREPASS_PIPELINE) {
        @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
            out.world_normal = vec3(0.0, 1.0, 0.0);
        }
        @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
            out.unclipped_depth = out.position.z;
            out.position.z = min(out.position.z, 1.0);
        }
        @if(MOTION_VECTOR_PREPASS) {
            out.previous_world_position = out.world_position;
        }
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = packed.instance_index;
    }
    return out;
}

@if(!PREPASS_PIPELINE)
struct Sum { colour: vec3<f32>, slope: vec2<f32>, rough: f32 }

@if(!PREPASS_PIPELINE)
fn lay(layer: i32, at: vec2<f32>, metres: f32, colour: vec3<f32>, bump: f32) -> Sum {
    let scan = textureSample(colours, repeat, at / metres, layer).rgb;
    let mean = textureSampleLevel(colours, repeat, vec2(0.5), layer, 12.0).rgb;
    let n = textureSample(normals, repeat, at / metres, layer).xyz * 2.0 - 1.0;
    // From afar only the repeating of a scan would be left of it.
    let seen = 0.85 * (1.0 - smoothstep(0.06, 0.32, max(length(dpdx(at)), length(dpdy(at)))));
    return Sum(colour * mix(vec3(1.0), scan / max(mean, vec3(0.01)), seen), n.xy * bump, 0.9);
}

// Beds in rows a pace apart: dug earth, and on it single plants, some missing.
@if(!PREPASS_PIPELINE)
fn bed(uv: vec2<f32>, at: vec2<f32>, f: f32, dice: f32) -> vec3<f32> {
    let earth = vec3(0.105, 0.080, 0.056) * (0.75 + 0.5 * detail(at, 0.35, f));
    let q = vec2(uv.x / 0.9, uv.y / 0.45);
    let plant = vec2(hash(floor(q)), hash(floor(q) + 31.0));
    let middle = fract(q) - 0.5 - 0.2 * (plant - 0.5);
    let leaf = 1.0 - smoothstep(0.12, 0.42, length(middle * vec2(1.0, 0.5)) + 0.35 * (detail(at, 0.12, f) - 0.5));
    let grown = step(dice * 0.6, plant.y) * leaf;
    let green = vec3(0.072, 0.092, 0.036) * season.tint * (0.7 + 0.6 * plant.x);
    return mix(mix(earth, green, grown * 0.85), vec3(0.092, 0.084, 0.048), smoothstep(0.12, 0.4, f));
}

@if(!PREPASS_PIPELINE)
fn grass_of(at: vec2<f32>, f: f32) -> vec3<f32> {
    let broad = breadth(at);
    let aerial = mix(textureSample(colours, repeat, at / NEAR_REPEAT_M, AERIAL_LAYER).rgb / AERIAL_MEAN,
                     vec3(1.0), smoothstep(1.0, 5.0, f));
    let wide = textureSample(colours, repeat, turned(at) / WIDE_REPEAT_M, AERIAL_LAYER).rgb / AERIAL_MEAN;
    let c = meadow(at, f, broad, patches(aerial, wide, broad), season.tint, season.dry, season.plain);
    return turf(i32(land.x), c, at, f);
}

// Crowns from far off, where trees are too small to stand by themselves.
@if(!PREPASS_PIPELINE)
fn crowns(c: vec3<f32>, at: vec2<f32>, f: f32, dense: f32) -> vec3<f32> {
    const CELL: f32 = 9.0;
    let q = at / CELL;
    let cell = floor(q);
    let here = hash(cell + 3.7);
    let middle = cell + 0.3 + 0.4 * vec2(hash(cell), hash(cell + 17.3));
    let r = length(q - middle);
    let crown = 1.0 - smoothstep(0.28, 0.45, r);
    let is_tree = step(here, dense);
    let seen = 1.0 - smoothstep(0.3, 1.1, f / CELL);
    let green = mix(vec3(0.052, 0.082, 0.026) * season.tint, vec3(0.085, 0.068, 0.054), hour.bare);
    let shade = 1.0 - 0.5 * is_tree * smoothstep(0.62, 0.40, length(q - middle - vec2(0.12, 0.12)));
    let one = mix(c * shade, green * (0.7 + 0.7 * hash(cell + 41.0)), crown * is_tree);
    let mean = mix(c, green, dense * 0.55);
    return mix(mean, one, seen);
}

@if(!PREPASS_PIPELINE)
fn band(at: f32, half: f32, px: f32) -> f32 {
    return clamp((half - abs(at)) / max(px, 0.005) + 0.5, 0.0, 1.0);
}

// The lamps of a street from far off, each a point of light. Where they would run
// together only every second is left, then every fourth: `apart` pixels from one to
// the next, so that a street stays a string of lights at any distance.
@if(!PREPASS_PIPELINE)
fn pearls(along: f32, px: f32, apart: f32) -> f32 {
    let thinned = log2(max(apart * px / LAMPS_M, 1.0));
    let every = LAMPS_M * exp2(floor(thinned));
    let nth = round((along - 0.5 * LAMPS_M) / every);
    let to = (along - 0.5 * LAMPS_M - nth * every) / (0.8 * max(px, 0.5));
    // Those that go next are fading already.
    let stays = select(1.0, 1.0 - fract(thinned), fract(0.5 * nth) > 0.25);
    return exp(-to * to) * stays;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr = pbr_input_from_standard_material(in, is_front);
    let world = in.world_position.xyz;
    let at = world.xz;
    let f = min(length(dpdx(at)), length(dpdy(at))) * 1.5;
    let look = look_of(in.instance_index, in.uv_b.x);
    let kind = i32(look.w / KIND_STEP);
    let half = in.uv_b.y;
    let share = fract(look.w);
    let lamps = floor(look.w - f32(kind) * KIND_STEP) / 100.0;
    let tint = look.rgb;
    let px = fwidth(in.uv);
    let across = abs(in.uv.y);
    let is_way = half > 0.0;
    // Metres inside the edge of a way, and how ragged that is.
    let rag = (detail(at, 1.9, f) - 0.5) * 0.7 + (detail(at, 0.5, f) - 0.5) * 0.35;
    let into = select(9.0, half - across, is_way);
    let blotch = detail(at, 16.0, f) * 0.55 + detail(at, 5.0, f) * 0.45;
    var s: Sum;
    var worn = 0.0;
    // How readily water stands here.
    var low = 0.0;

    switch kind {
        case EARTH: {
            s = lay(PATH_SCAN, at, 3.1, tint * (0.82 + 0.36 * blotch), 0.6);
            // Two ruts, and grass between them where few go.
            let rut = smoothstep(0.35, 0.15, abs(across - 0.8)) * step(1.1, half);
            s.colour *= 1.0 - 0.2 * rut;
            low = 0.22 * rut;
            let middle = smoothstep(0.55, 0.3, across + rag * 0.5) * step(1.6, half) * share;
            // The narrower, the less of it keeps to a line.
            let edge = smoothstep(0.85, 0.20, into + mix(2.6, 1.0, smoothstep(1.2, 2.6, half)) * rag);
            s.colour = mix(s.colour, grass_of(at, f), clamp(max(edge, middle * 0.8), 0.0, 1.0));
        }
        case COBBLES, TAR: {
            let walk = clamp(half * 0.27, 0.0, 2.4) * step(2.6, half) * step(0.3, share);
            let on_walk = select(0.0, clamp((walk - into) / max(px.y, 0.005) + 0.5, 0.0, 1.0), is_way);
            if kind == TAR {
                s = lay(SOIL_SCAN, at, 0.9, tint * (0.88 + 0.24 * blotch), 0.12);
                // Rolled: far more even than the soil whose grain it borrows.
                s.colour = mix(s.colour, tint * (0.88 + 0.24 * blotch), 0.6);
                s.rough = 0.82;
                // Patches where the street was dug up, and a line down its middle.
                s.colour *= 1.0 - 0.25 * step(0.72, noise(floor(in.uv / vec2(3.5, 1.6)) + 0.5)) * (1.0 - smoothstep(0.3, 1.0, f));
                let dash = band(in.uv.y, 0.07, px.y) * step(fract(in.uv.x / 7.0), 0.45) * step(4.4, half);
                s.colour = mix(s.colour, vec3(0.55), dash * 0.7 * (1.0 - smoothstep(0.1, 0.5, f)));
            } else {
                s = lay(COBBLE_SCAN, at, 2.1, tint * (0.84 + 0.32 * blotch), 0.9);
                s.rough = 0.78;
                // Dung and dust between the stones, thickest where no wheel sweeps it.
                let swept = smoothstep(0.55, 0.15, abs(across - 0.85)) * step(1.6, half);
                let filth = 0.55 * smoothstep(0.42, 0.75, blotch + 0.12 * rag) * (1.0 - 0.6 * swept);
                s.colour = mix(s.colour, vec3(0.135, 0.100, 0.066), filth);
                s.slope *= 1.0 - filth;
                if walk == 0.0 && is_way {
                    // The kennel down the middle, and the earth of the yards over the edge.
                    let kennel = smoothstep(0.55, 0.0, across + 0.15 * rag) * step(1.6, half);
                    s.colour *= 1.0 - 0.22 * kennel;
                    low += 0.30 * kennel;
                    let edge = smoothstep(0.75, 0.05, into + 1.3 * rag);
                    s.colour = mix(s.colour, vec3(0.155, 0.118, 0.080) * (0.8 + 0.4 * blotch), edge * 0.85);
                    s.slope *= 1.0 - edge;
                }
            }
            let slabs = vec3(0.205, 0.195, 0.176) * (0.80 + 0.36 * blotch)
                * (0.86 + 0.28 * hash(vec2(floor(in.uv.x / 1.1 + 0.5), sign(in.uv.y) + 7.0)));
            let joints = 1.0 - 0.25 * (1.0 - smoothstep(0.02, 0.05, abs(fract(in.uv.x / 1.1) - 0.5) * 1.1)) * (1.0 - smoothstep(0.02, 0.2, f));
            s.colour = mix(s.colour, slabs * joints, on_walk);
            s.slope *= 1.0 - on_walk;
            let kerb = select(0.0, band(into - walk, 0.09, px.y) * step(0.1, walk), is_way);
            s.colour = mix(s.colour, vec3(0.13, 0.125, 0.115), kerb * 0.8);
        }
        case YARD: {
            let wide = detail(at, 9.0, f);
            s = lay(PATH_SCAN, at, 2.7, tint * (0.80 + 0.40 * wide), 0.6);
            if lamps > 0.0 {
                // Yards wall to wall, each with its own use: dug, paved, grown over,
                // or trodden bare. Their edges wander, as nobody measured them.
                let q = in.uv + 1.3 * vec2(rag, detail(at.yx, 1.7, f) - 0.5);
                let row = floor(q.y / 9.5);
                let plot = vec2(floor(q.x / 7.5 + 0.37 * row), row);
                let dice = vec2(hash(plot + 5.0), hash(plot + 23.0));
                s.colour *= 0.78 + 0.40 * dice.y;
                let filth = smoothstep(0.50, 0.80, detail(at + 71.0, 4.0, f));
                s.colour = mix(s.colour, vec3(0.085, 0.072, 0.056), 0.6 * filth);
                low = 0.16 * filth;
                if dice.x < lamps {
                    let old = 0.55 * smoothstep(0.50, 0.72, detail(at + 5.0, 1.9, f)) + 0.25 * filth;
                    let flags = lay(COBBLE_SCAN, at, 2.6, vec3(0.150, 0.138, 0.120) * (0.74 + 0.5 * dice.y), 0.8);
                    s.colour = mix(flags.colour, s.colour, old);
                    s.slope = mix(flags.slope, s.slope, old);
                    s.rough = 0.8;
                } else if dice.x > 1.0 - share {
                    // Thin, and gone where they walk.
                    let bald = smoothstep(0.42, 0.62, blotch + 0.25 * rag);
                    s.colour = mix(grass_of(at, f) * 0.85, s.colour, bald);
                    s.slope *= bald;
                } else if dice.x > 0.93 - share {
                    s.colour = mix(s.colour, bed(in.uv, at, f, dice.y), 0.9);
                }
            } else {
                // Grass where nobody goes, earth where all go, in no order.
                let green = smoothstep(-0.16, 0.16, share - 0.5 + 1.7 * (blotch - 0.5) * (1.0 - abs(share - 0.5)));
                // Beds, dug in strips along the block.
                let plot = floor(in.uv / vec2(11.0, 9.0));
                let beds = step(hash(plot + 5.0), 0.12) * smoothstep(0.3, 0.7, share + 0.2);
                s.colour = mix(s.colour, grass_of(at, f), green);
                s.slope *= 1.0 - green;
                s.colour = mix(s.colour, bed(in.uv, at, f, hash(plot + 9.0)), beds * 0.8);
            }
            worn = 0.45 * share;
        }
        case GRASS: {
            s = Sum(grass_of(at, f), vec2(0.0), 0.93);
            // Kept short, and paler where people lie in the sun.
            s.colour *= 0.95 + 0.25 * smoothstep(0.55, 0.75, blotch);
            worn = 0.75 * share;
        }
        case FIELD: {
            // One crop to a field, in lands as broad as the plough turned them.
            let broad = mix(17.0, 70.0, land.y);
            let strip = floor(in.uv.y / broad + share * 7.0);
            let edge = abs(fract(in.uv.y / broad + share * 7.0) - 0.5) * 2.0;
            let own = hash(vec2(strip, floor(share * 97.0)));
            var crop = mix(tint, mix(tint.gbr, tint, 0.8) * (0.75 + 0.5 * own), 0.7);
            crop = mix(crop, crop * season.tint, 0.6);
            crop = mix(crop, vec3(0.20, 0.145, 0.09), 0.65 * season.dry * own);
            s = lay(SOIL_SCAN, at, 3.7, crop * (0.84 + 0.32 * breadth(at * 2.0)), 0.4);
            let fur = 0.5 + 0.5 * sin(in.uv.y * 6.28 / 1.6);
            s.colour *= mix(1.0, 0.86 + 0.28 * fur, 1.0 - smoothstep(0.2, 0.7, f));
            let balk = smoothstep(1.0 - 1.6 / broad, 1.0, edge) * (1.0 - smoothstep(1.0, 4.0, f));
            s.colour = mix(s.colour, grass_of(at, f), balk * 0.8);
        }
        case RAIL: {
            s = lay(GRAVEL_SCAN, at, 1.6, tint * (0.8 + 0.4 * blotch), 0.9);
            let track = abs(across - 2.35);
            let near = 1.0 - smoothstep(0.15, 0.6, f);
            let sleeper = step(fract(in.uv.x / 0.65), 0.38) * step(track, 1.3) * near;
            s.colour = mix(s.colour, vec3(0.055, 0.042, 0.032), max(sleeper, 0.35 * step(track, 1.3)) * 0.85);
            let iron = band(track - 0.72, 0.04, px.y);
            s.colour = mix(s.colour, vec3(0.34, 0.32, 0.31), iron);
            s.rough = mix(s.rough, 0.35, iron);
        }
        case STONE: {
            s = lay(COBBLE_SCAN, at, 3.6, tint * (0.86 + 0.28 * blotch), 0.5);
        }
        default: {
            s = lay(GRAVEL_SCAN, at, 2.2, tint * (0.55 + 0.75 * blotch), 0.8);
            s.colour = mix(s.colour, vec3(0.05, 0.045, 0.04), 0.5 * smoothstep(0.5, 0.75, detail(at, 23.0, f)));
            s.colour = mix(s.colour, grass_of(at, f), 0.6 * smoothstep(0.62, 0.8, detail(at + 9.0, 12.0, f)));
        }
    }
    let away = distance(world, view.world_position);
    if worn > 0.0 && i32(land.x) != 1 {
        let far = smoothstep(TREES_M.x, TREES_M.y, away);
        if far > 0.0 { s.colour = mix(s.colour, crowns(s.colour, at, f, worn), far); }
    }

    // Farther off than any shadow is drawn, the ground lies in the mean shade of the
    // houses round it: deep in courts and lanes, hardly any on the main streets.
    let afar = smoothstep(1.5, 5.0, f);
    if kind == YARD { s.colour *= mix(1.0, mix(0.35, 0.95, smoothstep(0.1, 0.8, share)), afar); }
    if is_way && (kind == COBBLES || kind == TAR) {
        s.colour *= mix(vec3(1.0), select(vec3(0.42, 0.39, 0.34), vec3(1.5, 1.42, 1.25), half > 4.5), afar);
    }

    // Trodden where people go, and thin over whatever sticks out of it.
    let trodden = f32(is_way) * smoothstep(0.0, 1.0, into);
    let drifts = 0.5 * detail(at, 7.0, f) + 0.3 * detail(at, 0.9, f) + 0.2 * detail(at, 0.25, f);
    let lies = smoothstep(0.0, 0.8, season.snow * 2.2 - 0.9 * drifts - 0.75 * trodden);
    let snow = lies * smoothstep(0.0, 0.1, season.snow);
    s.colour = mix(s.colour * (1.0 - 0.35 * smoothstep(0.0, 0.4, season.wet)), vec3(0.80, 0.81, 0.83), snow);
    // As the land shows its lanes: snow that feet and wheels have turned to dirt.
    s.colour = mix(s.colour, vec3(0.20, 0.17, 0.14), snow * trodden * 0.55);
    s.rough = mix(s.rough, 0.38, smoothstep(0.0, 0.4, season.wet) * (1.0 - snow));

    // Puddles, in ruts, gutters and where stones have sunk.
    let holds_water = kind != GRASS && kind != FIELD && kind != RAIL;
    let hollow = detail(at + 31.0, 1.5, f) * 0.55 + detail(at + 7.0, 5.0, f) * 0.45 + low;
    let pool = select(0.0, smoothstep(0.71, 0.77, hollow - 0.10 * (1.0 - season.wet))
        * smoothstep(0.03, 0.3, season.wet) * (1.0 - snow), holds_water);
    s.colour *= 1.0 - 0.6 * pool;
    s.rough = mix(s.rough, 0.07, pool);
    s.slope *= 1.0 - pool;

    let fade = 1.0 - smoothstep(0.1, 0.8, f);
    pbr.N = normalize(vec3(s.slope.x * fade, 1.0, -s.slope.y * fade));
    pbr.material.base_color = vec4(s.colour, 1.0);
    pbr.material.perceptual_roughness = s.rough;
    pbr.material.metallic = 0.0;
    pbr.material.reflectance = vec3(0.3);
    // It is drawn a little nearer than it lies, so it must not look for shadows from
    // under its own surface: that speckles it.
    pbr.world_position = vec4(world + vec3(0.0, 0.03 + 0.0015 * min(away, 100.0), 0.0), 1.0);

    // Lamps on both sides by turns, and each with its pool of light.
    if is_way && lamps > 0.0 && hour.dark > 0.0 {
        let nth = floor(in.uv.x / LAMPS_M);
        let side = select(-1.0, 1.0, fract(nth * 0.5) > 0.25);
        let to = vec2((fract(in.uv.x / LAMPS_M) - 0.5) * LAMPS_M, in.uv.y - side * max(half - 1.0, 0.0));
        let pools = s.colour * mix(0.45, 1.5, smoothstep(0.05, 0.3, f)) * mix(9.0 / (9.0 + dot(to, to)), 0.33, smoothstep(3.0, 14.0, f));
        let far = smoothstep(0.9, 3.0, px.x);
        let is_main = half > 4.5;
        let string = pearls(in.uv.x, px.x, select(11.0, 6.0, is_main)) * select(9.0, 20.0, is_main)
            * exp(-pow(in.uv.y / max(0.9 * px.y, 1.0), 2.0));
        // Most of them where all ways meet, at the old square.
        let middle = 0.7 + 3.0 * exp(-length(at) / 1500.0);
        pbr.material.emissive = vec4(LAMPLIGHT * (pools + string * middle * far) * lamps * hour.dark, 0.0);
    }

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
