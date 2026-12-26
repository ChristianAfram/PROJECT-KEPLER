// The colours of open grassland, shared by the ground (land.wesl) and the grass
// that grows on it (terrain/grass.wesl), so that the two always agree.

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

// The same noise with its slope: value in x, slope in yz.
fn sloped(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = hash(i);
    let b = hash(i + vec2(1.0, 0.0));
    let c = hash(i + vec2(0.0, 1.0));
    let d = hash(i + vec2(1.0, 1.0));
    let twist = a - b - c + d;
    return vec3(a + (b - a) * u.x + (c - a) * u.y + twist * u.x * u.y,
                du * (vec2(b - a, c - a) + twist * u.yx));
}

// The span of the map of what stands on the ground, as in settlement/contact.rs.
const FOOT_SPAN_M: f32 = 1024.0;

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }

// How the meadow varies from the size of a garden to that of a farm.
fn breadth(at: vec2<f32>) -> f32 { return noise(at / 610.0) * 0.6 + noise(at / 173.0) * 0.4; }

// Where an aerial scan, its mean divided out, has its patches: read once at
// NEAR_REPEAT_M and once, by `turned`, at WIDE_REPEAT_M.
const NEAR_REPEAT_M: f32 = 97.0;
const WIDE_REPEAT_M: f32 = 733.0;
const AERIAL_LAYER: i32 = 10;
const AERIAL_MEAN: vec3<f32> = vec3(0.171, 0.123, 0.028);

fn turned(at: vec2<f32>) -> vec2<f32> { return vec2(at.x * 0.6 - at.y * 0.8, at.x * 0.8 + at.y * 0.6); }

fn patches(near: vec3<f32>, wide: vec3<f32>, broad: f32) -> f32 {
    return clamp(0.5 + 0.55 * (lum(near) - 1.0) + 0.9 * (lum(wide) - 1.0) + 0.5 * (broad - 0.5), 0.0, 1.0);
}

// How the grass stands from one piece of land to the next, 0..1: grazed short and
// pale, or rank and dark. Its bounds wander, nobody drew them.
fn standing(at: vec2<f32>) -> f32 {
    let bent = at + 80.0 * vec2(noise(at / 95.0 + 3.0), noise(at / 95.0 + 51.0));
    return noise(bent / 230.0 + 21.0) * 0.62 + noise(bent / 77.0 + 9.0) * 0.38;
}

// Grass of every kind in one place: fresh, yellowing, clover, straw and bare.
fn meadow(at: vec2<f32>, f: f32, broad: f32, patchy: f32, tint: vec3<f32>, dry: f32, plain: f32) -> vec3<f32> {
    // Every patch is pulled out of the round, each size its own way.
    let bent = at + 26.0 * (vec2(noise(at / 31.0 + 11.0), noise(at / 31.0 + 47.0)) - 0.5)
        + 4.0 * (vec2(detail(at + 3.0, 5.0, f), detail(at + 61.0, 5.0, f)) - 0.5);
    let mid = detail(bent, 23.0, f);
    let small = detail(bent, 6.0, f);
    let tuft = detail(at, 1.3, f);
    var c = vec3(0.128, 0.150, 0.061);
    c = mix(c, vec3(0.176, 0.178, 0.080), smoothstep(0.34, 0.82, patchy + 0.25 * (mid - 0.5)));
    c = mix(c, vec3(0.104, 0.136, 0.048), smoothstep(0.48, 0.90, broad * 0.5 + mid * 0.6 - 0.05));
    // Clover in roundish colonies, its flowers paling it a little.
    let clover = smoothstep(0.62, 0.74, detail(bent + 71.0, 9.0, f) * 0.7 + tuft * 0.3);
    c = mix(c, vec3(0.108, 0.150, 0.054), clover * 0.6);
    var stands = 0.485;
    if plain < 0.5 { stands = standing(at); }
    c *= mix(vec3(1.0), vec3(0.66, 0.73, 0.60), 0.8 * smoothstep(0.50, 0.66, stands));
    c = mix(c, vec3(0.215, 0.200, 0.102), 0.6 * smoothstep(0.47, 0.32, stands));
    let straw = smoothstep(0.50, 0.92, small * 0.55 + tuft * 0.45 + 0.35 * (patchy - 0.5));
    // Straw is told apart from near by; from afar it only warms the green.
    c = mix(c, vec3(0.270, 0.228, 0.105), straw * mix(0.70, 0.32, smoothstep(0.05, 0.5, f)));
    let bare = smoothstep(0.70, 0.82, detail(bent + 13.0, 3.7, f) * 0.6 + small * 0.4);
    // Wetter hollows and drier humps, from a garden's size down to a stride.
    let ground = detail(bent + 5.0, 47.0, f) * 0.45 + detail(bent, 15.0, f) * 0.33 + detail(bent, 4.3, f) * 0.22;
    c *= mix(vec3(1.0), vec3(0.76, 0.90, 0.74), smoothstep(0.53, 0.70, ground));
    c = mix(c, vec3(0.220, 0.198, 0.104), 0.5 * smoothstep(0.46, 0.30, ground));
    c *= tint;
    // In autumn the grass stays green in places and dies brown in others.
    let autumn = smoothstep(1.06, 1.14, tint.x / tint.y);
    let dead = smoothstep(0.47, 0.64, detail(bent + 91.0, 34.0, f) * 0.6 + detail(bent + 7.0, 9.0, f) * 0.4);
    c = mix(c, vec3(0.135, 0.100, 0.052), autumn * 0.7 * dead);
    c = mix(c, c * vec3(0.82, 1.02, 0.85), autumn * (1.0 - dead));
    // Earth keeps its colour whatever the month does to the grass.
    c = mix(c, vec3(0.125, 0.092, 0.055), bare * mix(0.60, 0.35, smoothstep(0.05, 0.5, f)));
    let parched = clamp(dry * (0.75 + 0.9 * (broad - 0.35)) + 0.3 * dry * (mid - 0.5), 0.0, 1.0);
    c = mix(c, vec3(0.250, 0.212, 0.105), parched * 0.75);
    // The grain of blades and tufts, gone before it aliases.
    return c * (0.80 + 0.40 * tuft) * (0.86 + 0.28 * detail(at, 0.45, f));
}

// Wild growth that changes a hillside's hue: bracken, heath, rushes, dry ridges.
fn growth(c: vec3<f32>, at: vec2<f32>, steep: f32, damp: f32, f: f32, tint: vec3<f32>) -> vec3<f32> {
    let far_out = smoothstep(450.0, 1300.0, length(at));
    if far_out <= 0.0 { return c; }
    let rag = detail(at, 41.0, f) - 0.5;
    let heath = smoothstep(0.50, 0.92, noise(at / 290.0 + 5.0) + 0.55 * rag
        + 0.35 * (noise(at / 97.0) - 0.5) + steep * 1.3);
    let heath_colour = mix(vec3(0.100, 0.072, 0.048), vec3(0.135, 0.100, 0.038), noise(at / 131.0));
    let ridge = smoothstep(0.48, 0.88, noise(at / 470.0 + 19.0) + 0.3 * rag);
    let rush = smoothstep(0.56, 0.88, noise(at / 180.0 + 37.0) + 0.35 * rag + damp * 0.3);
    // From very far the patches melt into one another, or they look like
    // camouflage.
    let calm = 1.0 - 0.45 * smoothstep(3.0, 14.0, f);
    var out = mix(c, vec3(0.215, 0.180, 0.075) * tint, ridge * 0.6 * far_out * calm);
    out = mix(out, vec3(0.055, 0.075, 0.032), rush * 0.7 * far_out * calm);
    return mix(out, heath_colour, heath * 0.65 * far_out * calm);
}

// What a homeland makes of open ground: the valley's and nothing else is 0,
// the desert 1, the woods 2, the fells 3.
fn turf(land: i32, c: vec3<f32>, at: vec2<f32>, f: f32) -> vec3<f32> {
    let garden = detail(at + 7.0, 41.0, f) * 0.35 + noise(at / 160.0 + 7.0) * 0.25 + detail(at, 11.0, f) * 0.4;
    let tuft = detail(at, 2.1, f);
    switch land {
        case 1: {
            let groves = garden * 0.6 + noise(at / 190.0 + 17.0) * 0.4;
            // Watered ground is green where somebody tends it and tan between.
            let earth = vec3(0.285, 0.180, 0.090) * (0.75 + 0.5 * detail(at, 3.3, f));
            let cover = smoothstep(0.38, 0.62, groves + 0.35 * (tuft - 0.5));
            return mix(earth, c * vec3(0.78, 0.98, 0.70), 0.08 + 0.87 * cover);
        }
        case 2: {
            let moss = smoothstep(0.44, 0.72, detail(at + 3.0, 17.0, f) * 0.6 + detail(at, 4.7, f) * 0.4);
            let tawny = smoothstep(0.50, 0.72, garden + 0.4 * (tuft - 0.5));
            var out = mix(c * vec3(0.85, 0.82, 0.70), vec3(0.210, 0.142, 0.052) * (0.65 + 0.7 * tuft), tawny * 0.9);
            out = mix(out, vec3(0.062, 0.098, 0.014), moss * 0.85);
            return mix(out, vec3(0.105, 0.062, 0.030) * (0.7 + 0.6 * tuft), smoothstep(0.60, 0.74, detail(at + 29.0, 6.0, f)) * 0.85);
        }
        case 3: {
            // Whole slopes lean one way or the other, then patches within them.
            let wide = noise(at / 260.0 + 5.0) - 0.5;
            let n = detail(at, 37.0, f) * 0.55 + detail(at, 7.0, f) * 0.45 + 0.45 * wide;
            let m = detail(at, 17.0, f) * 0.6 + detail(at, 3.0, f) * 0.4 - 0.35 * wide;
            var out = mix(vec3(0.275, 0.180, 0.062), vec3(0.100, 0.102, 0.036), smoothstep(0.36, 0.60, n));
            out = mix(out, vec3(0.095, 0.056, 0.040), smoothstep(0.54, 0.68, m));
            out = mix(out, vec3(0.250, 0.255, 0.180), smoothstep(0.71, 0.82, detail(at + 57.0, 4.0, f) * 0.6 + m * 0.4) * 0.7);
            out *= 0.75 + 0.5 * tuft;
            // Short grazed grass about the houses.
            let home = 1.0 - smoothstep(170.0, 330.0, length(at) + 120.0 * (n - 0.5));
            return mix(out, c * vec3(1.0, 0.93, 0.85), home * 0.75);
        }
        default: { return c; }
    }
}
