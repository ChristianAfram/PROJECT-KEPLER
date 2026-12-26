// The ground from some 200 km up down to one: hills with their gullies, woods,
// meadows, beaches, shallows, dunes. near.rs says where the sim's shores and
// rivers run, how hilly, damp and wooded it is; all else here is made for the
// eye, from the place alone, so that it is the same from every height.
// Lengths are kilometres.

const TAU: f32 = 6.28318531;
// Waves along the block of noise, as in noise.rs.
const REPEAT: f32 = 16.0;
const TURN: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.36, 0.48, -0.80),
    vec3<f32>(-0.80, 0.60, 0.0),
    vec3<f32>(0.48, 0.64, 0.60),
);

// How much of waves this long the pixels can show.
fn seen(size: f32, pixel: f32) -> f32 {
    return clamp(size / (2.5 * pixel) - 1.0, 0.0, 1.0);
}

// Noise with waves of a size: its slope per wave, and its height in about -1..1.
fn wave(waves: texture_3d<f32>, wrapped: sampler, at: vec3<f32>, size: f32) -> vec4<f32> {
    let read = textureSampleLevel(waves, wrapped, at / (size * REPEAT), 0.0);
    return vec4<f32>(read.xyz * 3.0, read.w);
}

// Octaves from `size` down as far as the pixels show them; the slope is that
// per kilometre.
fn octaves(waves: texture_3d<f32>, wrapped: sampler, at: vec3<f32>, first: f32, most: i32, pixel: f32) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    var weight = 0.8;
    var size = first;
    var p = at;
    var back = mat3x3<f32>(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, 1.0, 0.0),
        vec3<f32>(0.0, 0.0, 1.0),
    );
    for (var i = 0; i < most; i++) {
        let share = seen(size, pixel) * weight;
        if share <= 0.0 {
            break;
        }
        let w = wave(waves, wrapped, p + vec3<f32>(3.7 * size), size);
        sum += share * vec4<f32>(back * w.xyz / size, w.w);
        // Turned each time, or the lattice would show.
        p = TURN * p;
        back = back * transpose(TURN);
        weight *= 0.68;
        size *= 0.47;
    }
    return sum;
}

fn hash(cell: vec3<f32>) -> u32 {
    let q = bitcast<vec3<u32>>(vec3<i32>(cell));
    var h = (q.x * 0x8da6b343u) ^ (q.y * 0xd8163841u) ^ (q.z * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    return h ^ (h >> 13u);
}

fn thirds(h: u32) -> vec3<f32> {
    return vec3<f32>(vec3<u32>(h, h >> 10u, h >> 20u) & vec3<u32>(1023u)) / 1023.0;
}

// Furrows one unit apart that lie square to `across`, which may turn from place
// to place: they bend with it, join and part. The cosine and the sine of where
// in a furrow the point lies.
fn furrows(at: vec3<f32>, across: vec3<f32>) -> vec2<f32> {
    let cell = floor(at);
    let f = at - cell;
    let u = f * f * (3.0 - 2.0 * f);
    var sum = vec2<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let corner = vec3<f32>(f32(i & 1), f32((i >> 1) & 1), f32(i >> 2));
        let off = f - corner - (thirds(hash(cell + corner)) - 0.5) * 0.9;
        let share = mix(1.0 - u, u, corner);
        let turn = dot(off, across) * TAU;
        sum += share.x * share.y * share.z * vec2<f32>(cos(turn), sin(turn));
    }
    return sum / max(length(sum), 0.25);
}

struct Relief {
    // Rise over run, as it is shaded.
    slope: vec3<f32>,
    // -1 in the hollows to 1 on the crests.
    crest: f32,
}

// Hills, and the gullies water has cut into them: each size of furrow runs down
// the slope that the greater ones have left, and so they branch.
fn relief(waves: texture_3d<f32>, wrapped: sampler, at: vec3<f32>, up: vec3<f32>, start: vec3<f32>, force: f32, watered: f32, pixel: f32) -> Relief {
    var slope = start;
    var crest = 0.0;
    var size = 14.0;
    var p = at;
    var share = force;
    // Large hills, or the water would not know which way to run.
    for (var i = 0; i < 2; i++) {
        let w = wave(waves, wrapped, p, size);
        slope += 0.55 * share * (w.xyz - up * dot(w.xyz, up));
        crest += 0.6 * share / force * w.w;
        share *= 0.32;
        size *= 0.40;
        p += vec3<f32>(5.3);
    }
    size = 4.6;
    var weight = 0.6;
    // In steep land the small gullies are as steep as the great ones, in gentle
    // land less and less so, the more the drier it is.
    let falls = length(slope);
    let fades = mix(mix(0.52, 0.80, watered), 0.88, smoothstep(0.15, 0.6, falls));
    var held = 1.0;
    for (var i = 0; i < 9; i++) {
        share = clamp(size / (3.5 * pixel) - 1.0, 0.0, 1.0);
        if share <= 0.0 {
            break;
        }
        let steep = length(slope);
        let across = cross(up, slope) / max(steep, 1e-4);
        let way = furrows(at / size, across);
        // On the level water cuts nothing.
        let on = mix(falls, steep, 0.4);
        let cut = share * held * 0.95 * on / (1.0 + 1.2 * on) * smoothstep(0.004, 0.05, steep);
        slope -= across * way.y * cut;
        crest += weight * share * held * way.x * smoothstep(0.01, 0.1, steep);
        held *= fades;
        weight *= 0.70;
        size *= 0.50;
    }
    return Relief(slope, clamp(crest, -1.0, 1.0));
}

struct Tree {
    // 1 under a crown.
    cover: f32,
    // How the crown leans there, along the picture's two sides.
    lean: vec2<f32>,
    tint: f32,
}

// Crowns, one at most in each unit square; `dense` is the share that stands.
fn crown(at: vec2<f32>, dense: f32) -> Tree {
    let cell = floor(at);
    let f = at - cell;
    var best = Tree(0.0, vec2<f32>(0.0), 0.0);
    var high = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let next = vec2<f32>(f32(i), f32(j));
            let h = hash(vec3<f32>(cell + next, 5.0));
            let dice = thirds(h);
            if fract(dice.z * 7.0 + dice.x) > dense {
                continue;
            }
            let radius = 0.42 + 0.34 * dice.z;
            let off = f - next - 0.15 - 0.7 * dice.xy;
            let r2 = dot(off, off) / (radius * radius);
            let dome = (1.0 - r2) * radius;
            if dome > high {
                high = dome;
                best = Tree(smoothstep(0.0, 0.12, dome), off / radius, dice.y);
            }
        }
    }
    return best;
}
