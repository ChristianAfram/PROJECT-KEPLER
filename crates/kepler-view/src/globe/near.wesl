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

// How a year colours a land: 1 where broad leaves have fallen, and where grass lies dull
// for want of warmth. `mean` is the warmth of the whole year, `warm` that of today.
struct Wither { leaves: f32, grass: f32 }

fn wither(warm: f32, mean: f32) -> Wither {
    // Where it is never cold nothing falls, and firs keep their needles.
    let yearly = smoothstep(21.0, 16.0, mean);
    return Wither(smoothstep(10.5, 5.5, warm) * yearly, smoothstep(10.0, 3.0, warm) * yearly);
}

const TWIGS: vec3<f32> = vec3<f32>(0.066, 0.054, 0.041);

fn dulled(colour: vec3<f32>, share: f32) -> vec3<f32> {
    let bright = dot(colour, vec3<f32>(0.2126, 0.7152, 0.0722));
    return mix(colour, bright * vec3<f32>(1.36, 1.00, 0.52), share);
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
    // And they are shallow there, or a low sun would comb the plain.
    var held = mix(0.3, 1.0, smoothstep(0.08, 0.32, falls));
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
    // 1 where the ray meets a crown.
    cover: f32,
    // Which way the crown faces there: along the picture's two sides, and up.
    faces: vec3<f32>,
    tint: f32,
}

// Crowns are balls of leaves standing on the ground, one at most in each unit
// square; `dense` is the share that stands. The first that a ray from the ground
// at `at` along `way` (up in z) would leave last: towards the eye it is the crown
// that is seen there, towards the sun the one whose shadow lies there.
fn crown(at: vec2<f32>, way: vec3<f32>, dense: f32, soft: f32) -> Tree {
    let run = way.xy / max(way.z, 0.2);
    let mid = 0.45;
    let q = at + run * mid;
    let cell = floor(q);
    var best = Tree(0.0, vec3<f32>(0.0, 0.0, 1.0), 0.0);
    var front = -1e3;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let next = cell + vec2<f32>(f32(i), f32(j));
            let dice = thirds(hash(vec3<f32>(next, 5.0)));
            if fract(dice.z * 7.0 + dice.x) > dense {
                continue;
            }
            // Many small ones, few great ones.
            let radius = 0.26 + 0.42 * dice.z * dice.z;
            let away = vec3<f32>(q - next - 0.15 - 0.7 * dice.xy, mid - 0.95 * radius);
            let along = dot(away, way);
            let gone = max(dot(away, away) - along * along, 0.0);
            let left = radius * radius - gone;
            if left <= 0.0 {
                continue;
            }
            let out = sqrt(left) - along;
            if out > front {
                front = out;
                best = Tree(smoothstep(0.0, soft, 1.0 - sqrt(gone) / radius), (away + way * out) / radius, dice.y);
            }
        }
    }
    return best;
}

// A way in the frame of a square's sides, which are not quite square to each
// other: its shares along them and up, of length one.
fn framed(way: vec3<f32>, right: vec3<f32>, above: vec3<f32>, up: vec3<f32>) -> vec3<f32> {
    let x = dot(way, right);
    let y = dot(way, above);
    let skew = dot(right, above);
    let flat = vec2<f32>(x - skew * y, y - skew * x) / (1.0 - skew * skew);
    return normalize(vec3<f32>(flat, dot(way, up)));
}

struct Dune {
    // Rise over run along the wind.
    rise: f32,
    // Height, 0 at the foot to 1 on the crest.
    tall: f32,
    // 1 where the crest's shadow lies.
    shadow: f32,
}

const CREST: f32 = 0.74;
// Height over spacing.
const DUNE: f32 = 0.105;

fn profile(phase: f32) -> f32 {
    if phase < CREST {
        let t = phase / CREST;
        return t * t * (2.2 - 1.2 * t);
    }
    let u = (phase - CREST) / (1.0 - CREST);
    return 1.0 - 1.5 * u + 0.5 * u * u * u;
}

// One dune from foot to foot: long and gently up the windward side to a sharp
// crest, then steeply down as sand falls. `sun` is how far along the wind the
// light travels for each unit it falls.
fn dune(phase: f32, height: f32, sun: f32) -> Dune {
    let tall = profile(phase);
    var rise = 0.0;
    if phase < CREST {
        let t = phase / CREST;
        rise = t * (4.4 - 3.6 * t) / CREST;
    } else {
        let u = (phase - CREST) / (1.0 - CREST);
        rise = -1.5 * (1.0 - u * u) / (1.0 - CREST);
    }
    // The crest that stands in the light's way, and the height of the ray that
    // grazes it here.
    let off = select(fract(CREST - phase), fract(phase - CREST), sun > 0.0);
    let ray = 1.0 - off / max(abs(sun) * DUNE * height, 1e-3);
    return Dune(rise * DUNE * height, tall, smoothstep(0.0, 0.05, ray - tall));
}
