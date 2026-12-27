// The planet's air, seen from outside and from within: single scattering by
// molecules and haze, the sun's light weakened on its way in. Lengths are
// kilometres, the planet's middle is the origin, y is north.

import bevy_pbr::render::mesh_view_bindings::lights;

const GROUND: f32 = 1000.0;
const TOP: f32 = 1055.0;
// The height in which air and haze thin to a third.
const AIR_H: f32 = 7.0;
const HAZE_H: f32 = 2.2;
// What is scattered per kilometre at sea level.
const AIR: vec3<f32> = vec3<f32>(0.0035, 0.0082, 0.0200);
const HAZE: f32 = 0.0026;
// Sunlight above the air, in the picture's own units.
const SUN: f32 = 3.0;
const PI: f32 = 3.14159265;

struct Air {
    light: vec3<f32>,
    through: vec3<f32>,
}

fn sun_way() -> vec3<f32> {
    return lights.directional_lights[0].direction_to_light;
}

// Where a ray enters and leaves a ball about the middle; the second is below
// the first if it misses.
fn hit(origin: vec3<f32>, way: vec3<f32>, radius: f32) -> vec2<f32> {
    let b = dot(origin, way);
    // Written so that nothing large is taken from nothing large.
    let off = origin - b * way;
    let under = radius * radius - dot(off, off);
    if under < 0.0 {
        return vec2<f32>(1.0, -1.0);
    }
    let half = sqrt(under);
    return vec2<f32>(-b - half, -b + half);
}

// The air a ray has to cross to space, in scale heights (Chapman, as Schueler
// approximates it). `mu` is the cosine from the upright.
fn mass(radius: f32, scale: f32, mu: f32) -> f32 {
    let x = radius / scale;
    let h = (radius - GROUND) / scale;
    let c = sqrt(PI * 0.5 * x);
    if mu >= 0.0 {
        return c / ((c - 1.0) * mu + 1.0) * exp(-h);
    }
    let sine = sqrt(max(1.0 - mu * mu, 0.0));
    let low = x * sine;
    let c_low = sqrt(PI * 0.5 * low);
    let through = 2.0 * c_low * exp(min(GROUND / scale - low, 40.0));
    return through - c / ((c - 1.0) * -mu + 1.0) * exp(-h);
}

// What is left of the sunlight at a point.
fn sunlight(at: vec3<f32>) -> vec3<f32> {
    let radius = max(length(at), GROUND);
    let mu = dot(at, sun_way()) / length(at);
    let air = AIR * (AIR_H * mass(radius, AIR_H, mu));
    let haze = HAZE * 1.1 * HAZE_H * mass(radius, HAZE_H, mu);
    // A low sun reddens what it lights a little more than the air alone would.
    let low = mix(vec3<f32>(1.0, 0.74, 0.54), vec3<f32>(1.0), smoothstep(-0.02, 0.3, mu));
    return exp(-(air + vec3<f32>(haze))) * low;
}

struct Sum {
    air: vec3<f32>,
    haze: vec3<f32>,
    depth_air: f32,
    depth_haze: f32,
}

// From `near` to `far` along the ray, in steps that grow: give the denser end
// as `near`. `before` is the optical depth between the eye and `near` when the
// steps go away from the eye.
fn walk(sum: ptr<function, Sum>, origin: vec3<f32>, way: vec3<f32>, low_end: f32, high_end: f32, away: bool) {
    let steps = 9;
    let start_air = (*sum).depth_air;
    let start_haze = (*sum).depth_haze;
    var whole_air = 0.0;
    var whole_haze = 0.0;
    if !away {
        for (var i = 0; i < steps; i++) {
            let a = f32(i) / f32(steps);
            let b = f32(i + 1) / f32(steps);
            let t = mix(low_end, high_end, (a * a + b * b) * 0.5);
            let d = abs(high_end - low_end) * (b * b - a * a);
            let h = max(length(origin + way * t) - GROUND, 0.0);
            whole_air += exp(-h / AIR_H) * d;
            whole_haze += exp(-h / HAZE_H) * d;
        }
    }
    var run_air = 0.0;
    var run_haze = 0.0;
    for (var i = 0; i < steps; i++) {
        let a = f32(i) / f32(steps);
        let b = f32(i + 1) / f32(steps);
        let t = mix(low_end, high_end, (a * a + b * b) * 0.5);
        let d = abs(high_end - low_end) * (b * b - a * a);
        let at = origin + way * t;
        let h = max(length(at) - GROUND, 0.0);
        let air = exp(-h / AIR_H) * d;
        let haze = exp(-h / HAZE_H) * d;
        var here_air = start_air + run_air + 0.5 * air;
        var here_haze = start_haze + run_haze + 0.5 * haze;
        if !away {
            here_air = start_air + whole_air - run_air - 0.5 * air;
            here_haze = start_haze + whole_haze - run_haze - 0.5 * haze;
        }
        let seen = exp(-(AIR * here_air + vec3<f32>(HAZE * 1.1 * here_haze)));
        let lit = seen * sunlight(at);
        (*sum).air += lit * air;
        (*sum).haze += lit * haze;
        run_air += air;
        run_haze += haze;
    }
    (*sum).depth_air = start_air + run_air;
    (*sum).depth_haze = start_haze + run_haze;
}

// Light the air adds along a ray up to `most` kilometres, and what it lets
// through from there.
fn scatter(origin: vec3<f32>, way: vec3<f32>, most: f32) -> Air {
    let span = hit(origin, way, TOP);
    let start = max(span.x, 0.0);
    let end = min(span.y, most);
    if end <= start {
        return Air(vec3<f32>(0.0), vec3<f32>(1.0));
    }
    var sum = Sum(vec3<f32>(0.0), vec3<f32>(0.0), 0.0, 0.0);
    // The thickest of the air is where the ray comes lowest.
    let lowest = clamp(-dot(origin, way), start, end);
    if lowest > start {
        walk(&sum, origin, way, lowest, start, false);
    }
    if end > lowest {
        walk(&sum, origin, way, lowest, end, true);
    }
    let mu = dot(way, sun_way());
    let molecules = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
    let g = 0.76;
    let forward = 3.0 / (8.0 * PI) * (1.0 - g * g) * (1.0 + mu * mu)
        / ((2.0 + g * g) * pow(1.0 + g * g - 2.0 * g * mu, 1.5));
    // Light scattered more than once, roughly, from all sides.
    let again = 0.035 * AIR;
    let light = SUN * (sum.air * (AIR * molecules + again) + sum.haze * HAZE * forward);
    let through = exp(-(AIR * sum.depth_air + vec3<f32>(HAZE * 1.1 * sum.depth_haze)));
    return Air(light, through);
}

// A film's curve, so that snow and glint do not clip.
fn develop(colour: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
    let x = colour * 0.70;
    var curve = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    // Deeper colour, as film has it.
    let grey = dot(curve, vec3<f32>(0.2126, 0.7152, 0.0722));
    curve = mix(vec3<f32>(grey), curve, 1.12);
    let grain = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715)))) - 0.5;
    return max(clamp(curve, vec3<f32>(0.0), vec3<f32>(1.0)) + grain / 700.0, vec3<f32>(0.0));
}

// By whole numbers: fractions of large ones run into stripes.
fn hash3(p: vec3<f32>) -> f32 {
    let q = bitcast<vec3<u32>>(vec3<i32>(p));
    var h = (q.x * 0x8da6b343u) ^ (q.y * 0xd8163841u) ^ (q.z * 0xcb1ab31fu);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32((h ^ (h >> 15u)) >> 8u) / 16777216.0;
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), u.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), u.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), u.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z) * 2.0 - 1.0;
}

// Octaves from `wave` kilometres down, each only while it is wider than two
// pixels, so that nothing sparkles.
fn grain(at: vec3<f32>, wave: f32, pixel: f32) -> f32 {
    var sum = 0.0;
    var weight = 0.6;
    var size = wave;
    for (var i = 0; i < 5; i++) {
        let fade = clamp(size / (2.5 * pixel) - 1.0, 0.0, 1.0);
        if fade <= 0.0 {
            break;
        }
        sum += weight * fade * noise3(at / size + vec3<f32>(17.0 * f32(i)));
        weight *= 0.6;
        size *= 0.47;
    }
    return sum;
}

// Clouds turn once an hour of real time about the axis.
fn turned(way: vec3<f32>, time: f32) -> vec3<f32> {
    let angle = time * (2.0 * PI / 3600.0);
    let s = sin(angle);
    let c = cos(angle);
    return vec3<f32>(c * way.x - s * way.z, way.y, s * way.x + c * way.z);
}
