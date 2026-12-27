// Trees, bushes and hedges, in the main pass and in the prepass and shadow
// passes. The vertex stage sways them, dresses each plant for the season by a
// number taken from where it stands, and turns the far pictures to the camera.
// See tree.rs for the vertex layout and material.rs for the uniform.

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::globals,
};
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::{
    io::{Vertex, VertexOutput, decompress_vertex},
    bindings::previous_view_uniforms,
};
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};
@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// The prepass has its own bindings for the view.
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

struct Foliage { tint: vec4<f32>, autumn: f32, bare: f32, blossom: f32, snow: f32, pictures_from: f32 }

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> season: Foliage;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var leaves: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var repeat: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var pictures: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var clamped: sampler;

// Layers of the leaf array (scripts/foliage.py).
const TWIGS: f32 = 8.0;
const BROWN: f32 = 9.0;
const BLOSSOM: f32 = 10.0;
const BIRCH_CARD: f32 = 14.0;
const WILLOW_CARD: f32 = 15.0;
const BARK_OAK: f32 = 17.0;
const BARK_BIRCH: f32 = 18.0;
const SCATTER: f32 = 20.0;
const HANGING_TWIGS: f32 = 22.0;
// Texels along a side of a layer.
const SIDE: f32 = 512.0;

// More than either array has layers, to pack the layer and the kind in one number.
const LAYERS: f32 = 64.0;

const WOOD: f32 = 0.0;
const BROADLEAF: f32 = 1.0;
const EVERGREEN: f32 = 2.0;
const PICTURE: f32 = 3.0;
const PICTURE_EVERGREEN: f32 = 4.0;
const FRUIT: f32 = 5.0;
const LITTER: f32 = 6.0;

const LUMA: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);
// Summer leaves, linear, in the order of `Species` in tree.rs: oak, beech, ash,
// thorn, fir, pine, birch, aspen, willow, dwarf birch, bilberry, juniper, date
// palm, its dead leaves, tamarisk, acacia, desert thorn, dates, hazel, heath and
// scrub willow.
const SUMMER = array<vec3<f32>, 21>(
    vec3(0.096, 0.134, 0.031), vec3(0.110, 0.170, 0.029), vec3(0.142, 0.192, 0.048),
    vec3(0.074, 0.115, 0.029), vec3(0.067, 0.108, 0.048), vec3(0.077, 0.113, 0.060),
    vec3(0.126, 0.180, 0.036), vec3(0.120, 0.168, 0.066), vec3(0.150, 0.198, 0.090),
    vec3(0.102, 0.132, 0.029), vec3(0.060, 0.114, 0.026), vec3(0.060, 0.086, 0.036),
    vec3(0.126, 0.174, 0.070), vec3(0.300, 0.198, 0.078), vec3(0.138, 0.180, 0.114),
    vec3(0.114, 0.144, 0.046), vec3(0.162, 0.156, 0.078), vec3(0.300, 0.102, 0.014),
    vec3(0.090, 0.138, 0.034), vec3(0.108, 0.106, 0.048), vec3(0.126, 0.156, 0.082));
const BIRCH: u32 = 6u;
const DWARF_BIRCH: u32 = 9u;
const BILBERRY: u32 = 10u;
const PALE_BARK: vec3<f32> = vec3(0.30, 0.29, 0.26);
// What a broadleaf may turn to in autumn.
const AUTUMN = array<vec3<f32>, 4>(
    vec3(0.36, 0.23, 0.020), vec3(0.30, 0.11, 0.014),
    vec3(0.17, 0.060, 0.016), vec3(0.14, 0.135, 0.026));
// The way of a turning leaf: yellow first, brown at the last.
const YELLOW: vec3<f32> = vec3(0.33, 0.27, 0.028);
const BROWNED: vec3<f32> = vec3(0.13, 0.066, 0.020);
const TWIG_COLOUR: vec3<f32> = vec3(0.085, 0.066, 0.052);
const DEAD_LEAF: vec3<f32> = vec3(0.21, 0.10, 0.030);
// The mean lightness to which `scripts/foliage.py` brings all leaves.
const MEAN: f32 = 0.12;
const BARK_FAR: vec3<f32> = vec3(0.070, 0.055, 0.042);

// The wind, metres of sway at the top of a tall tree and of a leaf.
const SWAY_M: f32 = 0.16;
const FLUTTER_M: f32 = 0.045;

fn hash(p: vec2<f32>, salt: f32) -> f32 {
    let q = fract((p + salt * 7.31) * vec2(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

struct Plant {
    world: vec3<f32>,
    // Layer and kind packed, then the light that reaches here.
    data: vec2<f32>,
    // rgb and how far to recolour the scan by it; below zero, multiply.
    colour: vec4<f32>,
}

// Which bough a point of a crown belongs to, as in impostor.rs.
fn branch(p: vec3<f32>) -> f32 {
    return 0.5 + 0.25 * (sin(p.x * 1.3 + p.y * 0.7) + sin(p.z * 1.6 - p.y * 1.1));
}

fn sway(world: vec3<f32>, origin: vec3<f32>, local: vec3<f32>, flutter: f32, time: f32) -> vec3<f32> {
    let phase = dot(origin.xz, vec2(0.071, 0.113));
    let high = clamp((world.y - origin.y) / 14.0, 0.0, 1.5);
    let gust = sin(time * 1.1 + phase) + 0.5 * sin(time * 2.3 + phase * 1.7);
    var moved = vec3(0.92, 0.0, 0.39) * gust * high * high * SWAY_M;
    let beat = time * 5.5 + dot(local, vec3(3.1, 4.7, 5.3)) + phase;
    moved += vec3(sin(beat), sin(beat * 1.3), cos(beat * 0.9)) * flutter * FLUTTER_M;
    return world + moved;
}

// Where a vertex is and what it looks like, for the plant at `origin`.
fn plant(local: vec3<f32>, model: mat4x4<f32>, uv: vec2<f32>, uv_b: vec2<f32>,
         colour: vec4<f32>, time: f32) -> Plant {
    // A picture shares its mesh with many others and stands where its corners are.
    let pictured = uv_b.y >= PICTURE && uv_b.y < FRUIT;
    let origin = select(model[3].xyz, (model * vec4(local, 1.0)).xyz, pictured);
    let cell = floor(origin.xz * 3.0);
    let h = vec3(hash(cell, 1.0), hash(cell, 2.0), hash(cell, 3.0));
    var layer = uv_b.x;
    let kind = floor(uv_b.y);
    let random = fract(uv_b.y) / 0.9;

    var out: Plant;
    if kind == WOOD {
        out.world = (model * vec4(local, 1.0)).xyz;
        out.world = sway(out.world, origin, local, 0.0, time);
        out.data = vec2(layer + LAYERS * kind, 1.0);
        out.colour = vec4(colour.rgb, -1.0);
        return out;
    }
    if kind == LITTER {
        // Leaves on the ground, from autumn to spring; folded away otherwise.
        let fallen = smoothstep(0.35, 0.9, season.autumn);
        let lies = random < fallen * (0.55 + 0.45 * colour.r);
        out.world = select(origin, (model * vec4(local, 1.0)).xyz, lies);
        out.data = vec2(SCATTER + LAYERS * kind, 0.85);
        let own = fract(random * 23.7);
        let shade = mix(YELLOW, BROWNED * 1.35, clamp(own * 0.95 + (colour.r - 0.5) * 0.7 + season.bare * 0.6, 0.0, 1.0));
        out.colour = vec4(shade * (0.75 + 0.5 * fract(random * 57.1)) / MEAN, 0.75);
        return out;
    }

    let species = u32(colour.g + 0.5);
    let base = SUMMER[species];
    let hue = vec3(1.0) + (h.y - 0.5) * vec3(0.50, 0.10, -0.35);
    var target_colour = base * hue * (0.76 + 0.48 * h.x);
    var strength = 0.7;
    let turns = kind == BROADLEAF || kind == FRUIT || kind == PICTURE;
    var shed = false;
    var brown = false;
    if turns {
        target_colour *= season.tint.rgb;
        // Each tree turns, and drops its leaves, at its own time, and on each
        // tree the boughs one by one, the sunny side first.
        var ahead = 0.0;
        if !pictured {
            let south = normalize((model * vec4(local, 1.0)).xz - origin.xz + vec2(0.001)).y;
            ahead = 0.8 * (branch(local) - 0.5) + 0.2 * south;
        }
        // How far this leaf is on its way, so that one crown holds green,
        // yellow and brown at once.
        let stage = clamp(season.autumn * 1.25 - h.z * 0.7 + (random - 0.5) * 0.7 + ahead, 0.0, 1.0)
            * step(0.001, season.autumn);
        var pick = u32(fract(h.x * 13.7) * 3.999);
        var yellow = YELLOW;
        var last = BROWNED;
        // Northern leaves have their own colours: yellow birches, red scrub.
        if species >= BIRCH {
            pick = select(0u, 1u, species == DWARF_BIRCH || species == BILBERRY);
            yellow = mix(YELLOW, AUTUMN[pick], 0.5);
            last = AUTUMN[pick];
        }
        let shade = 0.75 + 0.5 * h.y;
        target_colour = mix(target_colour, yellow * shade, smoothstep(0.08, 0.45, stage));
        target_colour = mix(target_colour, AUTUMN[pick] * shade, smoothstep(0.45, 0.7, stage));
        target_colour = mix(target_colour, last * shade, smoothstep(0.75, 1.0, stage));
        strength = mix(0.7, 0.95, smoothstep(0.0, 0.35, stage));
        let own = (h.z - 0.5) * 0.5 * step(0.001, season.bare) * step(season.bare, 0.999);
        let dropped = season.bare + own;
        if pictured {
            shed = dropped > 0.5;
        } else {
            shed = random < dropped;
        }
        brown = fract(random * 31.7) < colour.b;
    }

    if pictured {
        let centre = origin;
        // Folded away while the grown plant stands there.
        let near = distance(view.world_position, centre) < season.pictures_from;
        let size = select(colour.r, 0.0, near);
        let towards = normalize(view.world_position - centre);
        let right = normalize(cross(vec3(0.0, 1.0, 0.0), towards));
        let up = cross(towards, right);
        out.world = centre + right * size * (2.0 * uv.x - 1.0) + up * size * (1.0 - 2.0 * uv.y);
        if shed {
            layer += 1.0;
            target_colour = mix(TWIG_COLOUR, DEAD_LEAF, colour.b * 1.5);
        } else {
            target_colour *= 1.04;
        }
        out.data = vec2(layer + LAYERS * kind, 1.0);
        out.colour = vec4(target_colour, colour.a);
        return out;
    }

    out.world = (model * vec4(local, 1.0)).xyz;
    out.world = sway(out.world, origin, local, colour.a, time);
    target_colour *= 0.76 + 0.48 * branch(local);
    var recolour = vec4(target_colour / MEAN, strength);
    var light = colour.r;
    if shed {
        let hangs = layer == BIRCH_CARD || layer == WILLOW_CARD;
        layer = select(select(TWIGS, HANGING_TWIGS, hangs), BROWN, brown);
        recolour.a = 0.0;
        // Many bare sprays are folded away, most of them deep in the crown where
        // twigs die for want of light: a winter crown is open, and lit throughout.
        if !brown && fract(random * 7.7) < 0.33 + 0.65 * (1.0 - min(colour.r, 1.0)) {
            out.world = origin;
        }
        light = mix(light, 1.0, 0.65);
    } else if kind == FRUIT && fract(random * 17.3) < season.blossom {
        layer = BLOSSOM;
        recolour.a = 0.0;
    }
    out.data = vec2(layer + LAYERS * kind, light);
    out.colour = recolour;
    return out;
}

@vertex
fn vertex(packed: Vertex) -> VertexOutput {
    let v = decompress_vertex(packed, packed.instance_index);
    let model = mesh_functions::get_world_from_local(packed.instance_index);
    let now = plant(v.position, model, v.uv, v.uv_b, v.color, globals.time);

    var out: VertexOutput;
    out.position = position_world_to_clip(now.world);
    out.world_position = vec4(now.world, 1.0);
    out.uv = v.uv;
    out.uv_b = now.data;
    out.color = now.colour;

    let kind = floor(v.uv_b.y);
    // Passes that write no normals are not given the mesh's.
    var normal = vec3(0.0, 1.0, 0.0);
    @if(VERTEX_NORMALS) {
        normal = mesh_functions::mesh_normal_local_to_world(v.normal, packed.instance_index);
    }
    if kind == PICTURE || kind == PICTURE_EVERGREEN {
        normal = normalize(view.world_position - now.world);
    }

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
            let previous = mesh_functions::get_previous_world_from_local(packed.instance_index);
            let then = plant(v.position, previous, v.uv, v.uv_b, v.color,
                             globals.time - globals.delta_time);
            out.previous_world_position = vec4(then.world, 1.0);
        }
    }

    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = packed.instance_index;
    }
    @if(VISIBILITY_RANGE_DITHER) {
        out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
            packed.instance_index, model[3]);
    }
    return out;
}

struct Texel { colour: vec4<f32>, layer: f32, kind: f32 }

// The scan under a fragment; discards what the leaves leave open.
fn texel(uv: vec2<f32>, packed: f32, world: vec3<f32>) -> Texel {
    let all = floor(packed + 0.5);
    let kind = floor(all / LAYERS);
    let layer = i32(all - LAYERS * kind);
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    var out: Texel;
    out.kind = kind;
    out.layer = f32(layer);
    var cut = 0.5;
    if kind == PICTURE || kind == PICTURE_EVERGREEN {
        out.colour = textureSampleGrad(pictures, clamped, uv, layer, dx, dy);
        cut = 0.4;
        // Every second picture is of the bare plant.
        if kind == PICTURE && layer % 2 == 1 {
            let texels = f32(textureDimensions(pictures).x);
            let level = max(log2(texels * max(length(dx), length(dy))), 0.0);
            cut = clamp(hash(floor(uv * texels / exp2(floor(level))), 5.0), 0.04, 0.96);
        }
    } else {
        out.colour = textureSampleGrad(leaves, repeat, uv, layer, dx, dy);
        // Leaves and twigs smaller than a pixel: as many pixels show as they cover,
        // which reads as fine foliage and neither clots into flakes nor vanishes.
        if kind != WOOD {
            let level = max(log2(SIDE * max(length(dx), length(dy))), 0.0);
            let grain = hash(floor(uv * SIDE / exp2(floor(level))), 5.0);
            let thin = out.layer == TWIGS || out.layer == HANGING_TWIGS;
            let from_level = select(2.0, 0.0, thin);
            cut = mix(select(0.5, 0.42, thin), clamp(grain, 0.04, 0.96),
                smoothstep(from_level, from_level + 1.0, level));
            // A card seen on its edge would be a stroke in the air. Not for shadows,
            // whose view has no perspective, nor for leaves lying on the ground.
            if kind != LITTER && view.clip_from_view[3][3] == 0.0 {
                let face = cross(dpdx(world), dpdy(world));
                let sight = view.world_position - world;
                let open = abs(dot(face, sight)) / max(length(face) * length(sight), 1e-12);
                out.colour.a *= smoothstep(0.03, 0.2, open);
            }
        }
    }
    if kind != WOOD && out.colour.a < cut {
        discard;
    }
    return out;
}

@if(PREPASS_PIPELINE && PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    let found = texel(in.uv, in.uv_b.x, in.world_position.xyz);
    var out: FragmentOutput;
    @if(NORMAL_PREPASS) {
        out.normal = vec4(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
    }
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.frag_depth = in.unclipped_depth;
    }
    @if(MOTION_VECTOR_PREPASS) {
        let here = view.unjittered_clip_from_world * in.world_position;
        let there = previous_view_uniforms.unjittered_clip_from_world * in.previous_world_position;
        out.motion_vector = (here.xy / here.w - there.xy / there.w) * vec2(0.5, -0.5);
    }
    return out;
}

@if(PREPASS_PIPELINE && !PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    let found = texel(in.uv, in.uv_b.x, in.world_position.xyz);
}

// The normal of bark, turned by the slope of its height, which is in the scan's
// alpha, over the pixels beside this one; `deep` is metres from ridge to furrow.
@if(!PREPASS_PIPELINE)
fn furrowed(N: vec3<f32>, world: vec3<f32>, uv: vec2<f32>, layer: f32, high: f32, deep: f32) -> vec3<f32> {
    let dx = dpdx(uv);
    let dy = dpdy(uv);
    let right = textureSampleGrad(leaves, repeat, uv + dx, i32(layer), dx, dy).a - high;
    let down = textureSampleGrad(leaves, repeat, uv + dy, i32(layer), dx, dy).a - high;
    let across = dpdx(world);
    let along = dpdy(world);
    let a = cross(along, N);
    let b = cross(N, across);
    let area = dot(across, a);
    let slope = sign(area) * deep * (right * a + down * b);
    return normalize(abs(area) * N - clamp(slope, vec3(-1.5 * abs(area)), vec3(1.5 * abs(area))));
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    @if(VISIBILITY_RANGE_DITHER) {
        visibility_range_dither(in.position, in.visibility_range_dither);
    }
    let found = texel(in.uv, in.uv_b.x, in.world_position.xyz);
    var pbr = pbr_input_from_standard_material(in, is_front);
    let pictured = found.kind == PICTURE || found.kind == PICTURE_EVERGREEN;
    let wood = found.kind == WOOD;

    // Leaves are lit as parts of a crown, whichever side of the card shows.
    var N = normalize(in.world_normal);
    var light = in.uv_b.y;
    var colour: vec3<f32>;
    var leafy = 1.0;
    if pictured {
        let d = (in.uv - 0.5) * vec2(2.0, -2.0);
        N = normalize(view.world_from_view[0].xyz * d.x * 0.9
            + view.world_from_view[1].xyz * d.y * 0.9
            + N * 0.55 + vec3(0.0, 0.3, 0.0));
        leafy = found.colour.g;
        light = found.colour.r;
        // The baked shade of each bough, turned further where it is high.
        let own = in.color.rgb * (0.76 + 0.48 * found.colour.b);
        let warm = own * mix(vec3(0.68, 1.2, 1.1), vec3(1.25, 0.74, 0.6),
            smoothstep(0.25, 0.75, found.colour.b));
        colour = mix(select(BARK_FAR, PALE_BARK, in.color.a > 0.5),
                     mix(own, warm, season.autumn), leafy);
    } else if in.color.a < 0.0 {
        let high = found.colour.a;
        colour = found.colour.rgb * in.color.rgb * mix(0.62, 1.12, smoothstep(0.15, 0.7, high));
        leafy = 0.0;
        var deep = 0.022;
        if found.layer == BARK_OAK { deep = 0.045; }
        if found.layer == BARK_BIRCH { deep = 0.008; }
        N = furrowed(N, in.world_position.xyz, in.uv, found.layer, high, deep);
    } else {
        colour = found.colour.rgb;
        if in.color.a > 0.0 {
            colour = mix(colour * dot(in.color.rgb, LUMA), in.color.rgb * dot(colour, LUMA), in.color.a);
        }
    }
    colour *= light * light * 0.45 + light * 0.65;

    // Snow lies on what looks up, thickest on boughs and bare wood.
    let holds = select(0.55, 1.0, wood || found.kind == EVERGREEN || found.kind == PICTURE_EVERGREEN
        || found.layer == TWIGS || found.layer == HANGING_TWIGS);
    // In clumps, so that what is underneath shows between.
    let ragged = hash(floor(in.world_position.xz * 2.5 + in.world_position.y * 1.7), 9.0) - 0.5;
    let white = smoothstep(0.62, 1.0, N.y + 0.55 * ragged) * smoothstep(0.0, 0.7, season.snow) * holds;
    colour = mix(colour, vec3(0.55, 0.60, 0.69), white * 0.85);

    pbr.N = N;
    pbr.world_normal = N;
    pbr.material.base_color = vec4(colour, 1.0);
    pbr.material.perceptual_roughness = select(0.78, 0.95, wood);
    pbr.material.metallic = 0.0;
    pbr.diffuse_occlusion *= select(min(light + 0.15, 1.0), 1.0, wood);
    @if(STANDARD_MATERIAL_DIFFUSE_TRANSMISSION) {
        pbr.material.diffuse_transmission *= leafy * (1.0 - white);
    }

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, apply_pbr_lighting(pbr));
    return out;
}
