// Houses, walls and trees of a settlement, each built from its row of numbers. See
// pieces.rs for the rows and for the meshes, whose corners are only shares of a
// house. Doors and windows are painted on by counting floors and bays, and where
// they grow too small to see their mean is left, so that a street keeps its
// brightness however far away it is.

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions::calculate_motion_vector;
import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};
@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

struct Season { tint: vec3<f32>, dry: f32, snow: f32, wet: f32, plain: f32 }
struct Hour { dark: f32, awake: f32, autumn: f32, bare: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Season;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> hour: Hour;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> rows: array<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var colours: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var normals: texture_2d_array<f32>;

// As in pieces.rs.
const ROW = 8u;
const STEPS: f32 = 40.0;
const STEPS_UP: f32 = 256.0;
const MOST_M: f32 = 256.0;

const WALL = 0;
const SLOPE = 1;
const END = 2;
const EAVE = 3;
const CHIMNEY = 4;
const PARAPET = 5;
const HUT = 6;
const CROWN = 7;
const STEM = 8;

const TIMBER = 0u;
const CLAY = 1u;
const STONE = 2u;
const BRICK = 3u;
const RENDER = 4u;
const GLASS = 6u;
const RUBBLE = 7u;
const PLANKS = 8u;
const MUD_WALL = 9u;
const IRON_WALL = 10u;

const THATCH = 0u;
const SHINGLES = 1u;
const TILES = 2u;
const SLATE = 3u;
const MUD = 4u;
const TAR = 5u;
const IRON = 6u;
const TURF = 7u;
const OPEN = 8u;

const FLAT = 0u;
const GABLE = 2u;
const HIPPED = 3u;

const HOUSE = 0u;
const TREE = 2u;
const HOME = 0u;
const EMPTY = 1u;
const RUIN = 2u;

// Metres from the eye at which the cottages of the village give way to these; as
// in view.rs.
const COTTAGES_M = vec2<f32>(105.0, 125.0);
// How far a wall goes into the ground, and what sits on top of it.
const FOOT_M: f32 = 1.6;
const EAVE_M: f32 = 0.42;
const PARAPET_M: f32 = 0.6;
const CHIMNEY_M: f32 = 1.0;
// How far the upper floors of a timber house lean out over the street.
const JETTY_M: f32 = 0.45;
// Farther than this a crown is whole.
const GAPS_M: f32 = 160.0;
// Everything built is drawn this share nearer to the eye than it is, streets a
// little less, so that a coarse hillside far off never hides them.
const PULL: f32 = 0.0012;

// Lamplight behind a window, as in settlement/mod.rs.
const WINDOW: vec3<f32> = vec3(3.2, 1.45, 0.34);

struct Piece {
    at: vec3<f32>,
    facing: f32,
    half: vec2<f32>,
    wall: f32,
    rise: f32,
    skin: u32,
    cover: u32,
    shape: u32,
    used: u32,
    era: u32,
    floors: f32,
    kind: u32,
    seed: f32,
    is_cottage: bool,
    roof: vec3<f32>,
    paint: vec3<f32>,
    people: f32,
    houses: f32,
    age: f32,
}

fn pair(v: u32) -> vec2<f32> {
    return vec2(f32(v & 0xffffu), f32(v >> 16u)) / 65535.0 * MOST_M;
}

fn colour_of(v: u32) -> vec3<f32> {
    let root = vec3(f32(v & 31u) / 31.0, f32((v >> 5u) & 63u) / 63.0, f32((v >> 11u) & 31u) / 31.0);
    return root * root;
}

fn piece(i: u32) -> Piece {
    let o = i * ROW;
    let look = rows[o + 5u];
    let both = rows[o + 6u];
    let many = rows[o + 7u];
    let high = pair(rows[o + 4u]);
    let places = vec2(rows[o], rows[o + 1u]);
    let flat = (vec2<f32>(places & vec2(0x1fffffu)) - 1048576.0) / STEPS;
    let up = (f32((places.x >> 21u) | ((places.y >> 21u) << 11u)) - 2097152.0) / STEPS_UP;
    var p: Piece;
    p.at = vec3(flat.x, up, flat.y);
    p.facing = bitcast<f32>(rows[o + 2u]);
    p.half = pair(rows[o + 3u]);
    p.wall = high.x;
    p.rise = high.y;
    p.skin = look & 15u;
    p.cover = (look >> 4u) & 15u;
    p.shape = (look >> 8u) & 3u;
    p.used = (look >> 10u) & 3u;
    p.era = (look >> 12u) & 7u;
    p.floors = f32((look >> 15u) & 31u);
    p.kind = (look >> 20u) & 3u;
    p.seed = f32((look >> 22u) & 255u);
    p.is_cottage = ((look >> 30u) & 1u) == 1u;
    p.roof = colour_of(both & 0xffffu);
    p.paint = colour_of(both >> 16u);
    p.people = f32(many & 0xffffu);
    p.houses = f32((many >> 16u) & 255u);
    p.age = f32(many >> 24u) / 255.0;
    return p;
}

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

// Old frames settle: one end of a ridge lies lower than the other.
fn settled(p: Piece, side: f32) -> f32 {
    if p.houses != 1.0 { return 0.0; }
    return p.age * min(0.07 * p.rise, 0.4) * hash(vec2(p.seed, 23.0 + side));
}

// What the ground floor of a timber house stands back under the one above it.
fn jetty(p: Piece) -> f32 {
    let has_it = p.kind == HOUSE && p.skin == TIMBER && p.floors > 1.5 && p.houses == 1.0
        && p.used != RUIN && hash(vec2(p.seed, 29.0)) < 0.7;
    return select(0.0, JETTY_M, has_it);
}

struct Corner {
    // In the piece's own frame: x along the front, z out of it.
    at: vec3<f32>,
    normal: vec3<f32>,
    uv: vec2<f32>,
    // Breadth of the wall this is on, and whether it is front or back.
    wide: f32,
    front: f32,
}

// Moves the corners on the street side inwards.
fn stand_back(at: vec3<f32>, half: vec2<f32>, turned: bool, by: f32) -> vec3<f32> {
    if turned { return vec3(max(at.x, by - half.x), at.y, at.z); }
    return vec3(at.x, at.y, min(at.z, half.y - by));
}

// A corner of the mesh as a corner of this piece.
fn corner(p: Piece, t: vec3<f32>, n: vec3<f32>, part: i32, more: f32) -> Corner {
    var out: Corner;
    if p.kind == TREE {
        if part == CROWN {
            let lumps = 0.82 + 0.36 * hash(t.xz * 7.0 + vec2(p.seed, t.y * 5.0));
            out.at = vec3(t.x * p.half.x * lumps, p.wall + (0.5 + 0.5 * t.y) * p.rise * mix(1.0, lumps, 0.5),
                          t.z * p.half.y * lumps);
            out.normal = normalize(vec3(t.x / p.half.x, t.y * 2.0 / max(p.rise, 0.1), t.z / p.half.y));
        } else {
            let thick = 0.05 * p.half.x + 0.06;
            out.at = vec3(t.x * thick, t.y * (p.wall + 0.4 * p.rise) - 0.2, t.z * thick);
            out.normal = n;
        }
        out.uv = out.at.xy + out.at.zz;
        return out;
    }
    // The ridge runs along a. Gables to the street are the same house turned.
    let turned = p.shape == GABLE;
    let ha = select(p.half.x, p.half.y, turned);
    let hb = select(p.half.y, p.half.x, turned);
    let is_flat = p.shape == FLAT || p.rise < 0.01;
    let fine = more > 0.5 || part == EAVE;
    let over = select(0.0, EAVE_M, fine && !is_flat);
    let drop = over * p.rise / max(hb, 0.1);
    let hip = select(0.0, min(ha, hb) * 0.8 + over, p.shape == HIPPED);
    let has_parapet = is_flat && (p.kind == HOUSE || p.wall > 5.0);
    let slope = normalize(vec3(0.0, hb, p.rise));
    var at = vec3(0.0);
    var normal = n;
    var uv = vec2(0.0);
    var wide = 1.0;
    var gone = false;
    switch part {
        case WALL: {
            let top = p.wall + select(0.0, PARAPET_M, fine && has_parapet);
            let is_low = t.y < 0.3;
            let beam = p.wall / max(p.floors, 1.0);
            var y = select(-FOOT_M, top, t.y > 0.5);
            if t.y > 0.1 && t.y < 0.5 { y = beam; }
            at = vec3(t.x * ha, y, t.z * hb);
            if fine && is_low { at = stand_back(at, vec2(ha, hb), turned, jetty(p)); }
            let by_a = abs(n.z) > 0.5;
            wide = 2.0 * select(hb, ha, by_a);
            // From the left end for whoever looks at the wall.
            let along = select(-at.z * n.x, at.x * n.z, by_a);
            uv = vec2(0.5 * wide + along, at.y);
        }
        case SLOPE: {
            let up = t.y > 1.5;
            at = vec3(t.x * (ha + over - select(0.0, hip, up)),
                      select(p.wall - drop, p.wall + p.rise - settled(p, t.x), up), t.z * (hb + over));
            normal = select(vec3(0.0, slope.y, slope.z * n.z), vec3(0.0, 1.0, 0.0), is_flat);
            uv = vec2(at.x * n.z, select(0.0, length(vec2(hb + over, p.rise + drop)), up));
        }
        case END: {
            let up = t.y > 1.5;
            let hipped = p.shape == HIPPED;
            let out_m = select(0.0, over, hipped);
            at = vec3(t.x * (ha + out_m - select(0.0, hip, up)),
                      select(p.wall - select(0.0, drop, hipped), p.wall + p.rise - settled(p, t.x), up),
                      t.z * (hb + out_m));
            normal = select(n, normalize(vec3(n.x * p.rise, hip, 0.0)), hipped);
            wide = 2.0 * hb;
            uv = vec2(hb - t.z * n.x * hb, at.y);
            gone = is_flat;
        }
        case EAVE: {
            let ridge = abs(t.y - 2.0) < 0.5 || t.y > 3.5;
            let low = t.y > 2.5;
            at = vec3(t.x * (ha + over - select(0.0, hip, ridge)),
                      select(p.wall - drop, p.wall + p.rise, ridge) - select(0.0, 0.17, low),
                      t.z * (hb + over));
            if ridge { at.y -= settled(p, t.x); }
            if more > 1.5 {
                // The floor of a jetty.
                at = vec3(t.x * ha, p.wall / max(p.floors, 1.0), t.z * hb);
                if t.y < 0.3 { at = stand_back(at, vec2(ha, hb), turned, jetty(p)); }
            }
            uv = at.xy;
            gone = is_flat || (more > 1.5 && jetty(p) == 0.0);
        }
        case CHIMNEY: {
            let second = more > 0.5;
            let side = select(1.0, -1.0, fract(p.seed * 0.37) > 0.5) * select(1.0, -1.0, second);
            // At a gable, or somewhere along the ridge.
            let inner = select(1.0, 0.15 + 0.7 * hash(vec2(p.seed, 41.0)), hash(vec2(p.seed, 43.0)) < 0.45);
            at = vec3(side * inner * max(ha - 0.7, 0.0) + t.x * 0.45, select(p.wall, p.wall + p.rise + CHIMNEY_M, t.y > 0.5),
                      t.z * 0.38);
            uv = vec2(at.x + at.z, at.y);
            gone = is_flat || p.kind != HOUSE || p.used == RUIN || p.wall < 1.5
                || (second && (p.floors < 2.0 || fract(p.seed * 0.71) > 0.45));
        }
        case PARAPET: {
            let up = t.y > 0.5;
            let inset = select(0.3, 0.0, up);
            at = vec3(t.x * (ha - inset), p.wall + select(0.0, PARAPET_M, up), t.z * (hb - inset));
            normal = normalize(vec3(-n.x, 0.5, -n.z));
            uv = vec2(at.x + at.z, at.y);
            gone = !has_parapet;
        }
        case HUT: {
            at = vec3((0.3 * ha + t.x * 1.7) , p.wall + select(0.0, 2.5, t.y > 0.5), t.z * min(1.4, hb * 0.5));
            uv = vec2(at.x + at.z, at.y);
            gone = !is_flat || p.floors < 4.0 || p.used == RUIN;
        }
        default: { gone = true; }
    }
    if gone { at = vec3(0.0, -FOOT_M, 0.0); }
    if turned {
        at = vec3(at.z, at.y, -at.x);
        normal = vec3(normal.z, normal.y, -normal.x);
    }
    if p.houses == 1.0 {
        // Nothing old stands plumb.
        let lean = vec2(hash(vec2(p.seed, 31.0)), hash(vec2(p.seed, 37.0))) - 0.5;
        let by = 0.03 * p.age * max(at.y, 0.0) * f32(p.era < 3u);
        at = vec3(at.x + lean.x * by, at.y, at.z + lean.y * by);
    }
    out.at = at;
    out.normal = normal;
    out.uv = uv;
    out.wide = wide;
    out.front = select(0.0, 1.0, normal.z > 0.5) + select(0.0, 2.0, normal.z < -0.5);
    return out;
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    let v = decompress_vertex(packed, packed.instance_index);
    let part = i32(v.uv.x + 0.5);
    let index = mesh_functions::get_tag(packed.instance_index) + u32(v.uv_b.x + 0.5);
    let p = piece(index);
    // Shadows are cast without normals, and need none.
    var facing = vec3(0.0, 1.0, 0.0);
    @if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
        facing = v.normal;
    }
    let c = corner(p, v.position, facing, part, v.uv.y);
    // x along the front, z out of it.
    let ahead = vec3(cos(p.facing), 0.0, -sin(p.facing));
    let along = vec3(ahead.z, 0.0, -ahead.x);
    let world = p.at + along * c.at.x + vec3(0.0, c.at.y, 0.0) + ahead * c.at.z;
    let normal = normalize(along * c.normal.x + vec3(0.0, c.normal.y, 0.0) + ahead * c.normal.z);

    var out: VertexOutput;
    var shown = world;
    @if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS || MOTION_VECTOR_PREPASS) {
        shown = mix(world, view.world_position, PULL);
    }
    out.position = position_world_to_clip(shown);
    out.world_position = vec4(world, 1.0);
    out.uv = c.uv;
    out.uv_b = vec2(f32(index & 1023u), f32(index >> 10u));
    out.color = vec4(f32(part), c.wide, c.front, 1.0);

    @if(!PREPASS_PIPELINE) {
        out.world_normal = normal;
    }
    @if(PREPASS_PIPELINE) {
        @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS) {
            out.world_normal = normal;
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
    @if(VISIBILITY_RANGE_DITHER) {
        let model = mesh_functions::get_world_from_local(packed.instance_index);
        out.visibility_range_dither =
            mesh_functions::get_visibility_range_dither_level(packed.instance_index, model[3]);
        let away = distance(view.lod_view_world_position, p.at);
        if p.is_cottage && away < COTTAGES_M.y {
            let share = (away - COTTAGES_M.x) / (COTTAGES_M.y - COTTAGES_M.x);
            out.visibility_range_dither = i32(round(clamp(share, 0.0, 1.0) * 16.0)) - 16;
        }
    }
    return out;
}

// Near the eye a crown is ragged: gaps between its sprays.
fn is_gap(in: VertexOutput) -> bool {
    if i32(in.color.x + 0.5) != CROWN { return false; }
    let world = in.world_position.xyz;
    let away = distance(world, view.world_position);
    if away > GAPS_M { return false; }
    let q = world * 4.3;
    let spray = noise(q.xy + 0.7 * q.z) * 0.5 + noise(q.zy * 2.3 + 1.7 * q.x) * 0.3 + noise(q.xz * 5.1 + q.y) * 0.2;
    return spray < 0.42 * (1.0 - smoothstep(0.6 * GAPS_M, GAPS_M, away));
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    if is_gap(in) { discard; }
    var out: FragmentOutput;
    @if(NORMAL_PREPASS) {
        out.normal = vec4(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
    }
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.frag_depth = in.unclipped_depth;
    }
    @if(MOTION_VECTOR_PREPASS) {
        out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
    }
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    if is_gap(in) { discard; }
}

@if(!PREPASS_PIPELINE)
struct Surface { colour: vec3<f32>, rough: f32, glow: vec3<f32>, bump: f32, mirror: f32 }

// How much of a pixel lies in a box about the origin.
@if(!PREPASS_PIPELINE)
fn within(at: vec2<f32>, half: vec2<f32>, px: vec2<f32>) -> f32 {
    let c = clamp((half - abs(at)) / max(px, vec2(0.004)) + 0.5, vec2(0.0), vec2(1.0));
    return c.x * c.y;
}

// Share of a line of this width every so many metres, seen by so big a pixel.
@if(!PREPASS_PIPELINE)
fn lines(at: f32, every: f32, width: f32, px: f32) -> f32 {
    let d = abs(fract(at / every + 0.5) - 0.5) * every;
    let sharp = clamp((0.5 * width - d) / max(px, 0.002) + 0.5, 0.0, 1.0);
    return mix(sharp, width / every, smoothstep(0.35, 0.9, px / every));
}

// Windows too small to be seen one by one, when this share of them is lit: points of
// light a pixel wide, each for as many windows as lie round it. Coarser ones take
// over from finer ones as they go away.
@if(!PREPASS_PIPELINE)
fn sparks(uv: vec2<f32>, px: vec2<f32>, one: vec2<f32>, wall: f32, share: f32, seed: f32) -> vec3<f32> {
    const APART: f32 = 6.0;
    let coarse = log2(max(APART * max(px.x / one.x, px.y / one.y), 1.0));
    var sum = vec3(0.0);
    for (var i = 0; i < 2; i++) {
        let size = min(one * exp2(floor(coarse) + f32(i)), vec2(1.0e6, max(wall, one.y)));
        let cell = floor(uv / size);
        let luck = hash(cell + vec2(seed, 7.0 * f32(i)));
        let windows = size.x * size.y / (one.x * one.y);
        let is_lit = step(luck, 1.0 - exp(-share * windows));
        let to = (fract(uv / size) - 0.5) * size / (0.8 * px);
        let own = fract(luck * 61.0);
        let hue = mix(vec3(1.0, 0.82, 0.55), vec3(1.0, 1.05, 1.6), step(0.86, own));
        let weight = select(1.0 - fract(coarse), fract(coarse), i == 1);
        sum += hue * is_lit * exp(-dot(to, to)) * (1.6 + 9.0 * own * own) * weight;
    }
    return sum;
}

// Things for sale side by side on a board: `at` is metres along it and up from it.
// Colour, and whether there is anything at all.
@if(!PREPASS_PIPELINE)
fn wares(trade: i32, at: vec2<f32>, seed: f32) -> vec4<f32> {
    var wide = 0.27;
    var tall = 0.15;
    var a = vec3(0.34, 0.17, 0.06);
    var b = vec3(0.46, 0.29, 0.12);
    var is_round = true;
    switch trade {
        // Loaves; fruit and roots in heaps; cloth in bolts; pots and pans; jars.
        case 0: {}
        case 1: { wide = 0.095; tall = 0.30; a = vec3(0.13, 0.20, 0.04); b = vec3(0.50, 0.13, 0.04); }
        case 2: { wide = 0.15; tall = 0.36; a = vec3(0.10, 0.13, 0.24); b = vec3(0.45, 0.30, 0.20); is_round = false; }
        case 3: { wide = 0.24; tall = 0.24; a = vec3(0.12, 0.12, 0.13); b = vec3(0.40, 0.19, 0.09); }
        default: { wide = 0.11; tall = 0.25; a = vec3(0.10, 0.15, 0.09); b = vec3(0.42, 0.38, 0.30); is_round = false; }
    }
    if at.y < 0.0 { return vec4(0.0); }
    // Fruit lies in crates, a kind to each.
    let crate_of = floor(at.x / 0.57);
    let row = floor(at.x / wide);
    let own = hash(vec2(row, seed));
    let kind = select(own, hash(vec2(crate_of, seed + 3.0)), trade == 1);
    var x = (fract(at.x / wide) - 0.5) * 2.0;
    var y = at.y / (tall * (0.72 + 0.4 * own));
    var shape = 1.0;
    if trade == 1 {
        let heap = tall * (0.45 + 0.5 * (1.0 - pow(abs(fract(at.x / 0.57) - 0.5) * 2.0, 2.0)));
        shape = step(at.y, heap);
        y = fract(at.y / 0.08);
        let r = vec2(x, y * 2.0 - 1.0);
        x = min(length(r), 1.0);
    } else if is_round {
        shape = step(length(vec2(x, 2.0 * y - 1.0)), 1.0);
    } else {
        // Jars have a neck.
        let neck = select(0.92, 0.45, trade > 3 && y > 0.72);
        shape = step(abs(x), neck) * step(y, 1.0);
    }
    let dark = step(0.86, hash(vec2(row, seed + 9.0))) * f32(trade != 1);
    let colour = mix(a, b, smoothstep(0.15, 0.85, kind)) * (0.75 + 0.5 * own);
    return vec4(colour * (0.35 + 0.65 * sqrt(max(1.0 - x * x, 0.0))), shape * (1.0 - dark));
}

// What is behind the glass of a shop: a board with goods in the window, shelves
// along the far wall. `at` is from the middle of the pane.
@if(!PREPASS_PIPELINE)
fn shop(trade: i32, at: vec2<f32>, half: vec2<f32>, past: vec2<f32>, seed: f32, px: f32) -> vec3<f32> {
    const BOARD_M: f32 = 0.35;
    const SHELVES_M: f32 = 1.9;
    const SHELF_M: f32 = 0.46;
    let mean = vec3(0.150, 0.095, 0.052);
    let deep = at + past * SHELVES_M;
    let up = deep.y + half.y;
    let row = floor(up / SHELF_M);
    let on = up - row * SHELF_M;
    // Fruit is not kept on shelves; jars and tins stand behind it.
    let kept = select(trade, 4, trade <= 1);
    var back = wares(kept, vec2(deep.x + 40.0, on - 0.03), seed + 7.0 * row);
    back.a *= step(0.3, hash(vec2(floor(deep.x * 1.4), row + seed)));
    // A lamp hangs in the middle; it is darker towards the corners.
    let away = deep - vec2(0.0, 0.5);
    let lit = 0.25 + 0.75 / (1.0 + 0.5 * dot(away, away));
    var colour = mix(vec3(0.085, 0.060, 0.042), back.rgb * 0.75, back.a * step(row, 3.0));
    colour = mix(colour, vec3(0.10, 0.065, 0.040), step(on, 0.03));
    colour *= 0.42 * lit;
    // Somebody or something stands between.
    let person = deep - vec2(1.4 * hash(vec2(seed, 5.0)) - 0.7, -0.35);
    colour *= 1.0 - 0.6 * step(length(person / vec2(0.24, 0.75)), 1.0);
    let close = at + past * BOARD_M;
    let front = wares(trade, vec2(close.x + 40.0, close.y + half.y - 0.12), seed);
    colour = mix(colour, front.rgb, front.a);
    // The board itself, seen from above by whoever stands before it.
    let onto = close.y + half.y - 0.12;
    colour = mix(colour, vec3(0.20, 0.14, 0.09), step(onto, 0.0));
    return mix(colour, mean * 0.7, smoothstep(0.03, 0.14, px));
}

// The openings of a wall: doors and windows by floors and bays.
@if(!PREPASS_PIPELINE)
// `past` is how far the sight line has moved along the wall once it is a metre deep.
fn openings(s: ptr<function, Surface>, p: Piece, uv: vec2<f32>, px: vec2<f32>, wide: f32, front: f32,
            past: vec2<f32>) {
    let floors = max(p.floors, 1.0);
    let high = p.wall / floors;
    // How broad a bay is, and half of its window, by era.
    var bay = 3.0;
    var half = vec2(0.36, 0.46);
    switch p.era {
        case 0u: { bay = 3.4; half = vec2(0.34, 0.40); }
        case 1u: { bay = 2.7; half = vec2(0.40, 0.58); }
        case 2u: { bay = 2.3; half = vec2(0.46, 0.78); }
        case 3u: { bay = 2.4; half = vec2(0.50, 0.86); }
        default: { bay = 3.2; half = vec2(0.95, 0.72); }
    }
    let is_glass = p.skin == GLASS;
    let is_mud = p.skin == MUD_WALL;
    if is_glass { bay = 1.6; half = vec2(0.74, 0.5 * high - 0.35); }
    if is_mud { bay = 4.2; half = vec2(0.26, 0.34); }
    let bays = max(round(wide / bay), 1.0);
    let w = wide / bays;
    let cell = vec2(floor(uv.x / w), floor(uv.y / high));
    if uv.y < 0.0 || cell.y >= floors { return; }
    let at = vec2((fract(uv.x / w) - 0.5) * w, uv.y - cell.y * high);
    let luck = hash(vec2(cell.x + 17.0 * cell.y + 0.5, p.seed + 31.0 * front));
    let is_street = front == 1.0;
    let is_side = front == 0.0;
    // Few look out sideways, where the next house may stand.
    var there = 1.0;
    if is_side { there = select(step(luck, 0.45), 1.0, p.era == 4u); }
    if is_mud { there = step(luck, select(0.35, 0.6, is_street)); }

    let door_bay = floor(fract(p.seed * 0.618) * bays);
    let is_door = !is_side && cell.y == 0.0 && cell.x == door_bay && p.houses < 1.5;
    let sells = is_street && p.era >= 2u && floors >= 3.0 && p.houses < 1.5 && !is_glass
        && fract(p.seed * 0.29) < 0.55;
    let is_shop = sells && cell.y == 0.0 && !is_door;
    let trade = i32(fract(p.seed * 0.37) * 5.0);
    var middle = 0.5 * high + 0.18;
    if is_shop { half = vec2(0.5 * w - 0.22, 1.05); middle = 1.45; }
    let to = at - vec2(0.0, middle);
    if sells && uv.y < min(high, 3.15) {
        // A front of painted boards round the shop's windows, a fascia over them.
        let front_px = max(px.x, px.y);
        let sight = within(vec2(uv.x - 0.5 * wide, uv.y - 1.52), vec2(0.5 * wide - 0.12, 1.52), px)
            * (1.0 - smoothstep(0.3, 0.9, front_px));
        let hues = fract(p.seed * 0.53) * 5.0;
        var tone = vec3(0.030, 0.055, 0.040);
        if hues > 1.0 { tone = vec3(0.028, 0.036, 0.065); }
        if hues > 2.0 { tone = vec3(0.095, 0.022, 0.018); }
        if hues > 3.0 { tone = vec3(0.022, 0.020, 0.019); }
        if hues > 4.0 { tone = vec3(0.230, 0.205, 0.150); }
        let is_fascia = step(2.60, uv.y);
        let rim = 1.0 - within(vec2(uv.x - 0.5 * wide, uv.y - 2.83), vec2(0.5 * wide - 0.22, 0.17), px);
        let edge = within(vec2(0.0, uv.y - 2.62), vec2(1.0, 0.025), px) + within(vec2(0.0, uv.y - 3.02), vec2(1.0, 0.03), px);
        tone *= mix(1.0, mix(1.0, 0.62, rim), is_fascia) * (0.85 + 0.3 * noise(uv * vec2(1.3, 6.0) + p.seed));
        tone = mix(tone, vec3(0.32, 0.23, 0.10), clamp(edge, 0.0, 1.0) * 0.45);
        // Panels under the windows, kicked and splashed.
        let panel = within(vec2(at.x, uv.y - 0.21), vec2(0.5 * w - 0.3, 0.12), px);
        tone *= 1.0 - 0.25 * panel;
        (*s).colour = mix((*s).colour, tone, sight * 0.96);
        (*s).rough = mix((*s).rough, 0.5, sight);
        (*s).bump *= 1.0 - 0.8 * sight;
    }
    // Panes sit back in the wall, and more so in a thick one.
    let depth = select(0.10, 0.22, p.skin == STONE || p.skin == RUBBLE || is_mud);
    let inside = to + clamp(past * depth, -half, half);

    // Too fine to see one by one: leave their mean.
    let blur = smoothstep(0.35, 1.0, max(px.x / w, px.y / high));
    let there_mean = select(1.0, 0.5, is_side && p.era != 4u);
    let mean = 4.0 * half.x * half.y / (w * high) * there_mean * select(1.0, 0.4, is_mud);
    var pane = mix(within(to, half, px) * there, mean, blur);
    let frame = max(within(to, half + 0.1, px) * there - pane, 0.0) * (1.0 - blur);
    let sill = within(to + vec2(0.0, half.y + 0.12), vec2(half.x + 0.16, 0.07), px) * there * (1.0 - blur);

    var glass = vec3(0.028, 0.034, 0.040);
    // The reveal throws its shade on the top of the pane.
    glass *= 1.0 - 0.6 * smoothstep(half.y - 0.25, half.y, inside.y);
    // Curtains drawn, or at both sides, or a blind let down; or nothing.
    let hung = fract(luck * 19.7);
    let blind = mix(0.9, -0.3, fract(luck * 29.0)) * half.y;
    var cloth = 0.0;
    if hung < 0.22 { cloth = step(0.03, abs(inside.x)); }
    else if hung < 0.60 { cloth = step((0.45 + 0.3 * fract(luck * 53.0)) * half.x, abs(inside.x)); }
    else if hung < 0.80 { cloth = step(blind, inside.y); }
    if is_shop { cloth = 0.0; }
    let dyed = fract(luck * 41.0);
    var dye = mix(vec3(0.62, 0.55, 0.45), vec3(0.60, 0.20, 0.12), step(0.62, dyed));
    dye = mix(dye, vec3(0.26, 0.38, 0.24), step(0.84, dyed));
    dye *= 0.82 + 0.18 * sin(inside.x * 37.0 + 2.0 * sin(inside.y * 1.7));
    if p.used == HOME { glass = mix(glass, dye * 0.45, cloth * 0.55 * (1.0 - blur)); }
    if p.used == EMPTY {
        // Boarded up, or a black hole.
        glass = mix(vec3(0.010), vec3(0.10, 0.075, 0.05) * (0.7 + 0.3 * sin(to.y * 20.0)), step(luck, 0.4));
    }
    if p.used == RUIN { glass = vec3(0.012, 0.011, 0.010); }
    var bright = vec3(0.50, 0.48, 0.43);
    if p.era == 0u || p.skin == PLANKS { bright = (*s).colour * 0.55; }
    if p.era == 4u { bright = vec3(0.24, 0.25, 0.26); }
    if is_shop {
        bright = (*s).colour * 1.25 + 0.012;
        if p.used == HOME { glass = shop(trade, inside, half, past, p.seed + cell.x, max(px.x, px.y)); }
    }
    (*s).colour = mix((*s).colour, bright, clamp(frame + 0.8 * sill, 0.0, 1.0) * 0.9);
    // Bars of the window.
    let is_new = p.era == 4u;
    var bars = max(within(vec2(inside.x - select(0.0, 0.34 * half.x, is_new), 0.0), vec2(select(0.025, 0.035, is_new), 1.0), px),
                   within(vec2(0.0, inside.y - 0.25 * half.y), vec2(1.0, 0.022), px) * f32(!is_new));
    if is_shop {
        // Glass was rolled in small sheets: three to a window, and a row above.
        bars = max(lines(inside.x + half.x, 2.0 * half.x / 3.0, 0.035, px.x),
                   within(vec2(0.0, inside.y - 0.58 * half.y), vec2(9.0, 0.022), px));
    }
    glass = mix(glass, bright, bars * 0.85 * (1.0 - blur) * f32(p.used == HOME));
    // What is seen of the wall's own thickness, darkest under the lintel.
    let reveal = (1.0 - within(inside, half, px)) * (1.0 - blur);
    glass = mix(glass, (*s).colour * select(0.75, 0.32, inside.y > half.y), reveal);
    (*s).colour = mix((*s).colour, glass, pane);
    let shiny = f32(p.used == HOME) * (1.0 - reveal);
    // Rain runs off the ends of a sill and leaves its dirt there.
    let below = -(to.y + half.y + 0.19);
    let runs = smoothstep(0.0, 0.06, below) * (1.0 - smoothstep(0.15, 0.75, below))
        * smoothstep(half.x * 0.55, half.x, abs(to.x)) * (1.0 - smoothstep(half.x + 0.08, half.x + 0.20, abs(to.x)));
    if !is_shop { (*s).colour *= 1.0 - 0.5 * runs * there * (1.0 - blur) * (0.3 + 0.7 * p.age); }
    // Shutters, folded back against the wall, now and then one gone.
    let has_shutters = p.era < 3u && !is_shop && !is_mud && p.skin != PLANKS && hash(vec2(p.seed, 47.0)) < 0.55;
    if has_shutters && !is_door {
        let leaf = vec2(half.x * 0.5 + 0.02, half.y + 0.03);
        let side = sign(to.x);
        let off = vec2(abs(to.x) - half.x - leaf.x - 0.05, to.y);
        let hangs = step(0.08, fract(luck * 23.0 + 0.5 * side)) * there * (1.0 - blur);
        let board = within(off, leaf, px) * hangs;
        let hues = fract(p.seed * 0.43);
        var tone = mix(vec3(0.095, 0.120, 0.090), vec3(0.085, 0.105, 0.130), step(0.4, hues));
        tone = mix(tone, vec3(0.150, 0.095, 0.060), step(0.7, hues));
        let slats = 0.72 + 0.28 * abs(sin(to.y * 31.4));
        let rim = within(off, leaf - 0.06, px);
        (*s).colour = mix((*s).colour, tone * mix(1.0, slats, rim) * (0.75 + 0.35 * luck), board);
        (*s).bump *= 1.0 - board;
        // The shade it throws on the wall beside it.
        let shade = within(off + vec2(-0.05, 0.05), leaf, px) * hangs - board;
        (*s).colour *= 1.0 - 0.45 * max(shade, 0.0);
    }
    (*s).rough = mix((*s).rough, 0.14, pane * shiny);
    (*s).mirror = pane * shiny;
    (*s).bump *= 1.0 - pane;

    if is_door {
        let d = at - vec2(0.0, 1.05);
        let leaf = within(d, vec2(0.5, 1.05), px) * (1.0 - blur);
        let round_it = within(d, vec2(0.64, 1.19), px) * (1.0 - blur) - leaf;
        var wood = mix(vec3(0.10, 0.06, 0.035), vec3(0.06, 0.09, 0.075), step(0.5, fract(p.seed * 0.17)));
        if p.used == RUIN { wood = vec3(0.012); }
        let clear = within(to, half + 0.2, px) * (1.0 - leaf);
        (*s).colour = mix((*s).colour, p.paint * 0.8, clear * (1.0 - blur));
        (*s).colour = mix((*s).colour, bright, round_it * 0.8);
        (*s).colour = mix((*s).colour, wood * (0.8 + 0.4 * lines(d.x, 0.17, 0.03, px.x)), leaf);
        (*s).rough = mix((*s).rough, 0.6, leaf);
        pane *= 1.0 - (1.0 - blur);
        (*s).mirror = pane;
    }

    // One lamp for every two people who are in and awake, a window each.
    let windows = 2.0 * floors * (max(round(2.0 * p.half.x / bay), 1.0) + 0.45 * max(round(2.0 * p.half.y / bay), 1.0));
    // Where there is a shop, the first of them hangs in it.
    let lamps = 0.5 * p.people * hour.awake;
    let in_shop = f32(sells && p.used == HOME && lamps >= 1.0);
    let share = lamps / windows;
    if is_shop && in_shop > 0.0 && hour.dark > 0.0 {
        let inside_lit = shop(trade, inside, half, past, p.seed + cell.x, max(px.x, px.y)) * 4.6 + vec3(0.06);
        (*s).glow += WINDOW * vec3(1.0, 1.06, 1.35) * inside_lit * hour.dark * pane * (1.0 - 0.9 * bars) * (1.0 - reveal) * (1.0 - blur);
    }
    let lit = min(share, 1.0) * hour.dark;
    if lit > 0.0 && p.used == HOME {
        let upstairs = clamp((lamps - in_shop) / windows, 0.0, 1.0) * hour.dark;
        let burns = step(fract(luck * 5.7 + p.seed * 0.13), upstairs) * f32(!is_shop);
        let hue = mix(vec3(1.0), vec3(0.85, 1.05, 1.9), f32(p.era == 4u) * 0.7 * fract(luck * 3.1));
        // A room behind it with a lamp somewhere, darker away from it and dark where
        // things stand along its far wall; or the light through a cloth.
        let deep = to + past * 1.4;
        let lamp = deep - vec2((fract(luck * 3.7) - 0.5) * 1.6, 0.35);
        let things = step(deep.y, -0.25 - 0.35 * hash(vec2(floor(deep.x * 1.7), luck * 90.0)));
        let room = (0.10 + 0.95 / (1.0 + 2.6 * dot(lamp, lamp))) * (1.0 - 0.7 * things);
        let seen = mix(vec3(room), dye * 0.75 * (0.5 + 0.5 / (1.0 + dot(lamp, lamp))), cloth);
        // From across the street a room is one light.
        let whole = smoothstep(0.03, 0.15, max(px.x, px.y));
        let one = hue * burns * pane * (0.45 + 0.5 * fract(luck * 11.0)) * mix(seen, mix(vec3(0.95), dye * 1.3, cloth * 0.6), whole) * (1.0 - 0.9 * bars) * (1.0 - reveal);
        let many = sparks(uv, px, vec2(w, high), p.wall, share * there_mean, p.seed + 31.0 * front);
        (*s).glow += WINDOW * mix(one, many, blur) * mix(1.0, hour.dark, blur);
    }
}

@if(!PREPASS_PIPELINE)
fn foliage(p: Piece, world: vec3<f32>, N: vec3<f32>, px: f32) -> Surface {
    var s: Surface;
    let own = hash(vec2(p.seed, 4.0));
    let fine = 1.0 - smoothstep(0.3, 1.2, px);
    let leaf = noise(world.xz * 2.3 + world.y * 1.7) * 0.6 + noise(world.zx * 5.1 - world.y * 3.0) * 0.4;
    var colour = p.roof * season.tint * mix(1.0, 0.45 + 1.1 * leaf, fine);
    let turned = clamp(hour.autumn * 1.9 - own * 0.9, 0.0, 1.0);
    colour = mix(colour, mix(vec3(0.30, 0.19, 0.02), vec3(0.22, 0.09, 0.015), own) * (0.6 + 0.8 * leaf), turned);
    // Bare crowns are a haze of twigs.
    colour = mix(colour, vec3(0.085, 0.068, 0.054) * (0.6 + 0.8 * leaf), step(own * 0.8 + 0.1, hour.bare));
    let deep = smoothstep(-0.7, 0.5, N.y);
    s.colour = mix(colour * (0.35 + 0.65 * deep), vec3(0.8), smoothstep(0.3, 0.8, N.y + leaf - 0.4) * season.snow * 0.8);
    s.rough = 0.9;
    s.bump = 0.0;
    return s;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    if is_gap(in) { discard; }
    var pbr = pbr_input_from_standard_material(in, is_front);
    let index = u32(in.uv_b.x + 0.5) + (u32(in.uv_b.y + 0.5) << 10u);
    let p = piece(index);
    let part = i32(in.color.x + 0.5);
    let world = in.world_position.xyz;
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let px = abs(dx) + abs(dy);
    var N = normalize(pbr.world_normal);
    var s: Surface;

    if p.kind == TREE {
        let size = length(fwidth(world));
        if part == STEM {
            s.colour = vec3(0.075, 0.060, 0.045);
            s.rough = 0.95;
        } else {
            s = foliage(p, world, N, size);
            // Clumps of leaves catch the light one by one.
            let q = world * 1.3;
            let tilt = vec3(noise(q.xy + 3.0), noise(q.yz + 7.0), noise(q.zx + 11.0)) - 0.5;
            N = normalize(N + tilt * 1.5 * (1.0 - smoothstep(0.4, 1.6, size)));
        }
    } else {
        let is_hip = part == END && p.shape == HIPPED;
        let is_roof = part == SLOPE || is_hip;
        var layer = 0;
        var metres = 2.6;
        var strength = 1.0;
        if is_roof {
            switch p.cover {
                case THATCH: { layer = 7; metres = 2.6; }
                case SHINGLES: { layer = 8; metres = 2.4; }
                case TILES: { layer = 9; metres = 2.2; }
                case SLATE: { layer = 8; metres = 1.9; strength = 0.5; }
                case MUD: { layer = 13; metres = 3.5; strength = 0.6; }
                case IRON: { layer = 4; metres = 3.0; strength = 0.3; }
                case TURF: { layer = 12; metres = 2.5; }
                case OPEN: { layer = 11; metres = 2.0; }
                default: { layer = 0; metres = 5.0; strength = 0.3; }
            }
        } else {
            switch p.skin {
                case STONE: { layer = 2; metres = 2.8; }
                case RUBBLE: { layer = 3; metres = 2.4; }
                case PLANKS, IRON_WALL: { layer = 4; metres = 2.2; }
                case MUD_WALL: { layer = 13; metres = 3.0; strength = 0.6; }
                case BRICK, GLASS: { layer = 0; metres = 3.0; strength = 0.4; }
                default: { layer = 0; metres = 2.6; strength = 0.6; }
            }
        }
        let uv = in.uv * vec2(1.0, -1.0) / metres + vec2(p.seed * 0.37, p.seed * 0.11);
        let scan = textureSample(colours, repeat, uv, layer).rgb;
        let mean = textureSampleLevel(colours, repeat, vec2(0.5), layer, 12.0).rgb;
        // From afar only the repeating of a scan would be left of it.
        let grain = mix(scan / max(mean, vec3(0.01)), vec3(1.0), smoothstep(0.06, 0.32, max(px.x, px.y)));
        var relief = textureSample(normals, repeat, uv, layer).xyz * 2.0 - 1.0;
        if is_roof && p.cover <= TILES {
            // Battens sag between the rafters.
            relief += vec3(0.30 * p.age * (vec2(noise(world.xz * 1.1), noise(world.zx * 1.1 + 5.0)) - 0.5), 0.0);
        }
        // Damp and soot: broad stains that differ from house to house.
        let stain = noise(world.xz * 0.45 + world.y * 0.3) * 0.6 + noise(world.xz * 1.9 + world.y * 1.1) * 0.4;
        s.bump = strength;
        s.rough = 0.88;
        s.glow = vec3(0.0);

        if is_roof {
            // No two roofs are laid from one kiln, nor one roof in one year.
            let kiln = 0.86 + 0.28 * noise(world.xz * 0.9 + p.seed);
            s.colour = p.roof * kiln * mix(vec3(1.0), grain, select(0.75, 0.5, p.cover == TILES));
            // Moss and lichen come with the years, and nobody scrapes them off an
            // empty house.
            let moss = smoothstep(1.05 - 0.75 * p.age, 1.25 - 0.45 * p.age, stain + 0.2);
            let green = mix(vec3(0.085, 0.095, 0.035), vec3(0.10, 0.10, 0.085), step(3.0, f32(p.cover)));
            s.colour = mix(s.colour, green * (0.6 + 0.8 * grain.g), moss * select(0.45, 0.8, p.used != HOME));
            s.colour *= 1.0 - 0.25 * p.age * stain;
            // Seen from afar without their shaded sides, joints and soot, roofs would be
            // all sky.
            s.colour *= mix(vec3(1.0), vec3(0.92, 0.76, 0.64), smoothstep(1.5, 5.0, max(px.x, px.y)));
            if p.cover == TAR {
                s.colour *= 0.86 + 0.28 * noise(world.xz * 0.21);
                s.rough = 0.95;
            }
            if p.cover == IRON || p.cover == SLATE { s.rough = 0.62; }
            if p.cover == OPEN {
                // Beams and rubble, then weeds.
                let weeds = smoothstep(0.35, 0.6, stain);
                s.colour = mix(vec3(0.045, 0.036, 0.028) * grain, vec3(0.075, 0.100, 0.032), weeds * 0.75);
            }
            if p.cover == TURF { s.colour *= season.tint; }
            // The ridge, a course of its own.
            if p.rise > 0.5 && p.houses > 0.0 && p.cover != THATCH {
                let to_ridge = p.wall + p.rise + p.at.y - world.y;
                s.colour *= 1.0 - 0.22 * (1.0 - smoothstep(0.08, 0.16, to_ridge)) * (1.0 - smoothstep(0.2, 0.6, px.y));
            }
        } else if part == EAVE {
            s.colour = vec3(0.13, 0.10, 0.075) * (0.7 + 0.4 * grain.g);
        } else if part == CHIMNEY {
            s.colour = mix(p.paint, vec3(0.16, 0.08, 0.055), select(0.7, 0.2, p.skin == STONE));
            s.colour *= grain * (1.0 - 0.6 * smoothstep(-0.5, 0.0, world.y - (p.at.y + p.wall + p.rise + CHIMNEY_M)));
        } else if part == HUT || part == PARAPET {
            s.colour = p.paint * 0.85 * grain;
        } else {
            // No two neighbours whitewashed in one year, or bought from one kiln.
            let own = hash(vec2(p.seed, 61.0));
            s.colour = p.paint * mix(vec3(1.0), grain, 0.8) * mix(vec3(0.74, 0.72, 0.70), vec3(1.10, 1.05, 0.98), own);
            let up = world.y - p.at.y;
            if p.skin == BRICK {
                // Courses, with every other one set off by half a brick.
                let course = floor(in.uv.y / 0.075);
                let joint = max(lines(in.uv.y, 0.075, 0.012, px.y),
                                lines(in.uv.x + 0.12 * (course % 2.0), 0.24, 0.012, px.x));
                let one = hash(vec2(floor(in.uv.x / 0.24 + 0.5 * (course % 2.0)), course));
                let seen = 1.0 - smoothstep(0.1, 0.3, max(px.x, px.y) / 0.24);
                s.colour *= 1.0 + (one - 0.5) * 0.5 * seen;
                s.colour = mix(s.colour, vec3(0.36, 0.33, 0.29), joint * 0.6);
            }
            let floors = max(p.floors, 1.0);
            let high = p.wall / floors;
            if p.skin == TIMBER && up > 0.0 {
                // Each carpenter has his own way: posts wide or close, a rail or none,
                // a brace where the wind pushes. Hewn by eye, so nothing is quite even.
                let close = 1.5 + 0.9 * hash(vec2(p.seed, 7.0));
                let bays = max(round(in.color.y / close), 1.0);
                let w = in.color.y / bays;
                let level = up + 0.03 * sin(in.uv.x * 1.3 + p.seed);
                let bent = in.uv.x + 0.03 * sin(up * 1.7 + floor(in.uv.x / w + 0.5) * 2.0);
                let cell = floor(vec2(in.uv.x / w, level / high));
                let post = lines(bent, w, 0.17, px.x);
                let plate = lines(level, high, 0.22, px.y);
                let has_rail = step(hash(vec2(p.seed, 11.0)), 0.6);
                let rail = lines(level + 0.52 * high, high, 0.13, px.y) * has_rail;
                let lean = select(-1.0, 1.0, hash(cell + p.seed) > 0.5);
                let brace = lines(in.uv.x + lean * fract(level / high) * w, w, 0.15, px.x + 0.5 * px.y)
                    * step(hash(cell.yx + p.seed * 1.3), 0.22) * (1.0 - smoothstep(0.3, 0.8, px.x));
                let beam = clamp(max(max(post, plate), max(rail, brace)), 0.0, 1.0);
                let oak = mix(vec3(0.075, 0.055, 0.040), vec3(0.150, 0.125, 0.100), hash(vec2(p.seed, 13.0)));
                // The plaster swells between the beams and is dirtiest beside them.
                s.colour *= 0.80 + 0.20 * (0.5 - 0.5 * cos(6.2832 * bent / w));
                s.colour = mix(s.colour, oak * (0.55 + 0.7 * grain.g), beam * 0.9);
            }
            let sight = normalize(world - view.world_position);
            let flat_n = normalize(in.world_normal);
            let right = cross(vec3(0.0, 1.0, 0.0), flat_n);
            if p.kind == HOUSE && part != END { openings(&s, p, vec2(in.uv.x, up), px, in.color.y, floor(in.color.z + 0.5),
                         vec2(dot(sight, right), sight.y) / max(-dot(sight, flat_n), 0.15)); }
            // A string course at each floor since masons build by drawing.
            if p.era >= 2u && p.era < 4u && p.kind == HOUSE && p.houses > 0.0 {
                let band = lines(up, high, 0.14, px.y) * step(0.5, up);
                s.colour = mix(s.colour, vec3(0.42, 0.40, 0.35), band * 0.45);
            }
            // Mud splashes on the foot of a wall, rain streaks below its top.
            s.colour *= mix(1.0, 0.58, (1.0 - smoothstep(0.0, 0.9, up + 0.5 * stain)));
            s.colour *= 1.0 - 0.22 * p.age * smoothstep(0.35, 0.75, noise(vec2(in.uv.x * 1.9, up * 0.23 + p.seed)));
            if p.skin == IRON_WALL { s.rough = 0.6; }
            if p.kind == HOUSE && p.skin != GLASS {
                // Soot of its years: thick under the eaves and where no rain comes,
                // washed off in streaks. A town of coal has more than one of wood.
                let years = (0.30 + 0.70 * p.age) * select(0.35, 1.0, p.era == 2u || p.era == 3u);
                let high_up = smoothstep(0.2, 1.0, up / max(p.wall, 1.0));
                let streaks = 0.6 * noise(vec2(in.uv.x * 0.7 + p.seed * 3.0, up * 0.22)) + 0.4 * noise(vec2(in.uv.x * 3.7, up * 0.5 + p.seed));
                let cloud = noise(vec2(in.uv.x, up) * 0.33 + p.seed);
                let soot = smoothstep(0.32, 0.86, 0.42 * streaks + 0.38 * cloud + 0.30 * high_up);
                s.colour *= mix(vec3(1.0), vec3(0.42, 0.395, 0.375), soot * years * 0.62 * (1.0 - s.mirror));
                if (p.skin == RENDER || p.skin == CLAY) && p.age > 0.3 {
                    // Where damp has lifted the plaster, near the ground most: ragged
                    // holes with the wall behind them, and a paler rim.
                    let q = vec2(in.uv.x, up);
                    let rot = 0.50 * noise(q * 0.7 + p.seed * 7.0) + 0.28 * noise(q * 2.3) + 0.22 * noise(q * 7.0)
                        + 0.16 * smoothstep(2.5, 0.2, up) + 0.08 * p.age;
                    let bare = smoothstep(0.80, 0.82, rot) * (1.0 - s.mirror);
                    let rim = smoothstep(0.765, 0.80, rot) * (1.0 - bare) * (1.0 - s.mirror);
                    let courses = lines(up, 0.075, 0.014, px.y);
                    let behind = mix(vec3(0.150, 0.090, 0.066), vec3(0.24, 0.22, 0.19), 0.6 * courses) * grain;
                    s.colour = mix(s.colour * (1.0 + 0.12 * rim), behind, bare * 0.85);
                }
            }
        }
        if p.used == EMPTY && p.kind == HOUSE && p.houses > 0.0 { s.colour *= vec3(0.70, 0.71, 0.68); }

        // The surface's own directions, from how uv runs over it.
        let wx = dpdx(world);
        let wy = dpdy(world);
        let a = cross(wy, N);
        let b = cross(N, wx);
        let T = a * dx.x + b * dy.x;
        let B = a * dx.y + b * dy.y;
        let size = inverseSqrt(max(max(dot(T, T), dot(B, B)), 1.0e-20));
        let flatter = s.bump * (1.0 - smoothstep(0.05, 0.4, max(px.x, px.y)));
        N = normalize(T * size * relief.x * flatter + B * size * relief.y * flatter + N * max(relief.z, 0.4));

        let lies = smoothstep(0.35, 0.75, N.y) * smoothstep(0.1, 0.7, season.snow * 1.3 - 0.2 * stain);
        s.colour = mix(s.colour * (1.0 - 0.3 * season.wet), vec3(0.87, 0.865, 0.86), lies);
        s.rough = mix(s.rough, 0.35, season.wet * 0.5 * (1.0 - lies));
        // Streets are narrow and take the sky from the foot of their houses.
        pbr.diffuse_occlusion *= mix(0.62, 1.0, smoothstep(-0.5, 5.0, world.y - p.at.y));
    }

    if s.mirror > 0.0 {
        // Old panes lie a little askew each, and show the sky or the houses opposite.
        let pane = floor(vec2(in.uv.x * 1.3, world.y * 0.8));
        let tilt = vec3(hash(pane + p.seed), hash(pane.yx + p.seed), hash(pane + 9.0)) - 0.5;
        N = normalize(N + s.mirror * 0.05 * tilt);
        let R = reflect(normalize(world - view.world_position), N);
        let roofs = clamp((p.wall - (world.y - p.at.y) + 2.0) / 13.0, 0.0, 1.1)
            * (0.75 + 0.5 * noise(vec2(atan2(R.x, R.z) * 6.0, p.seed)));
        let sky = smoothstep(-0.04, 0.04, R.y / max(length(R.xz), 0.05) - roofs);
        pbr.specular_occlusion = mix(1.0, mix(0.22, 1.0, sky), s.mirror);
    }
    if p.kind == HOUSE && hour.dark > 0.0 {
        // By night walls have no colour of their own to speak of, and in a street
        // with lamps they take that of the lamps.
        s.colour *= mix(vec3(1.0), vec3(0.62, 0.53, 0.43), hour.dark);
        let lamps = select(select(0.0, 0.6, p.era == 3u), 1.0, p.era == 4u);
        let up = world.y - p.at.y;
        let pools = 0.35 + 0.65 * smoothstep(0.35, 0.8, noise(world.xz * 0.075));
        let near = 1.0 - smoothstep(0.08, 0.5, max(px.x, px.y));
        s.glow += s.colour * vec3(1.0, 0.56, 0.20) * 0.34 * lamps * pools * near * hour.dark
            * exp(-pow(max(up - 2.5, 0.0) / 5.0, 2.0)) * (1.0 - s.mirror);
    }

    pbr.N = N;
    pbr.material.base_color = vec4(s.colour, 1.0);
    pbr.material.perceptual_roughness = s.rough;
    pbr.material.metallic = 0.0;
    pbr.material.reflectance = vec3(mix(0.3, 0.6, s.mirror));
    // As the windows of the village: a glow that no exposure changes.
    pbr.material.emissive = vec4(s.glow, 0.0);
    let away = distance(world, view.world_position);
    pbr.world_position = vec4(world + normalize(in.world_normal) * (0.03 + 0.0015 * min(away, 100.0)), 1.0);

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
