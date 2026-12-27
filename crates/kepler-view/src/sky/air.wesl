// What lies between the eye and the land, and above it: clouds and stars on the
// sky, cloud shadows, haze and valley mist on the ground (entry `air`, before
// temporal anti-aliasing), then rain or snow (entry `rain`, after it, so that
// the history does not wash the streaks away). Inputs: see air.rs.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Air {
    eye: vec4<f32>,        // xyz, near plane
    forward: vec4<f32>,    // xyz, frame number
    right: vec4<f32>,      // xyz times the tangent of half the width, seconds
    up: vec4<f32>,         // xyz times the tangent of half the height, cover
    sun: vec4<f32>,        // towards the sun or moon, how closed the sheet is
    sunlit: vec4<f32>,     // light on a cloud, strength of cloud shadows
    above: vec4<f32>,      // sky light on cloud tops, star shine
    below: vec4<f32>,      // light on cloud bases, rain darkness
    haze: vec4<f32>,       // colour, density per metre
    glow: vec4<f32>,       // haze about the sun, star turn
    mist: vec4<f32>,       // floor, depth, density per metre, height of the haze
    drift: vec4<f32>,      // wind, metres east and south; fall of rain; snow
    weather: vec4<f32>,    // rain share, daylight, pixel size, veil over the sky
    march: vec4<f32>,      // steps through the clouds, towards the sun; lamps, wet air per metre
    lamps: array<vec4<f32>, 8>,     // where, how far the light goes
    lamplight: array<vec4<f32>, 8>, // its strength as shown
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var clamped: sampler;
@group(0) @binding(2) var depth_texture: texture_depth_2d;
@group(0) @binding(3) var<uniform> air: Air;
@group(0) @binding(4) var cloud_map: texture_2d<f32>;
@group(0) @binding(5) var repeat: sampler;
@group(0) @binding(6) var billows: texture_3d<f32>;

// How much of a cloud's shadow is seen close to the eye.
const SHADE_ABOUT_EYE: f32 = 0.3;
// Clouds stand in this layer above the village square, metres.
const BASE: f32 = 1200.0;
const TOP: f32 = 2300.0;
const MAP_M: f32 = 14000.0;
const BILLOW_M: f32 = 1400.0;
// As in noise.rs.
const EDGE: vec2<f32> = vec2<f32>(-0.03, 0.14);
// How far towards the sun the shade of a cloud is gathered, metres.
const LIGHT_REACH_M: f32 = 440.0;
// Extinction per metre of the densest cloud.
const EXTINCTION: f32 = 0.014;
// Clouds farther than this melt into the haze, metres.
const CLOUD_FADE_M: f32 = 32000.0;
const WARP_M: f32 = 220.0;
// Metres over which the banks of mist repeat, how finely they are gathered, and
// the most the mist hides.
const BANKS_M: f32 = 9000.0;
const MIST_STEPS: i32 = 4;
const MIST_COVERS: f32 = 0.86;
// Far off the red is lost last: how thick the haze is for each colour.
const HAZE_HUES: vec3<f32> = vec3<f32>(0.84, 1.0, 1.24);
// The heavier air that lies in the low ground beyond the near distance: from how
// far, how high over the river it thins, and how much thicker it is.
const LOW_AIR_FROM_M: f32 = 1200.0;
const LOW_AIR_DEPTH_M: f32 = 55.0;
const LOW_AIR: f32 = 1.8;
// A lamp's glow grows no brighter nearer to it than this, metres.
const HALO_CORE_M: f32 = 0.22;
const VIGNETTE: f32 = 0.26;
// A moonlit cloud: how thin its body is against a day cloud, and the light on
// its thin edges, all about and more towards the moon.
const NIGHT_BODY: f32 = 0.55;
const NIGHT_RIM: f32 = 1.1;
const NIGHT_RIM_TOWARDS: f32 = 5.0;
// The clouds are marched above this height of the ray, read flat below that.
const LEVEL_FROM: f32 = 0.12;
const LEVEL_TO: f32 = 0.3;
const STANDS_UP: f32 = 0.16;
const DEEP_BLUE: vec3<f32> = vec3<f32>(0.68, 0.86, 1.08);
// What is left of the moonlit sky.
const NIGHT_SKY: vec3<f32> = vec3<f32>(0.3, 0.36, 0.5);

fn interleaved_noise(p: vec2<f32>, frame: f32) -> f32 {
    let q = p + 5.588238 * (frame % 64.0);
    return fract(52.9829189 * fract(dot(q, vec2<f32>(0.06711056, 0.00583715))));
}

fn hash(p: vec2<f32>) -> vec3<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yzz) * q.zyx);
}

fn footprint(here: f32) -> f32 {
    let threshold = 1.0 - air.up.w;
    return smoothstep(threshold + EDGE.x, threshold + EDGE.y, here);
}

fn map_at(p: vec2<f32>) -> vec2<f32> {
    return textureSampleLevel(cloud_map, repeat, (p + air.drift.xy) / MAP_M, 0.0).rg;
}

fn density(p: vec3<f32>, fine: bool) -> f32 {
    let height = (p.y - BASE) / (TOP - BASE);
    if height <= 0.0 || height >= 1.0 {
        return 0.0;
    }
    let at = (p + vec3<f32>(air.drift.x, 0.0, air.drift.y)) / BILLOW_M;
    var lumps = textureSampleLevel(billows, repeat, at, 0.0).r;
    // Bend the outline differently at every height, so no cloud has walls.
    // Bend the outline differently at every height, so no cloud has walls.
    let bend = vec2<f32>(lumps, textureSampleLevel(billows, repeat, at.zxy * 0.9 + 0.37, 0.0).r) - 0.5;
    let here = map_at(p.xz + bend * WARP_M);
    let sheet = air.sun.w;
    let under = footprint(here.r - 0.12 * height);
    if under <= 0.0 && sheet <= 0.0 {
        return 0.0;
    }
    // Rounded tops that rise higher in the middle of a cloud, ragged bases.
    let tall = mix(0.2, 1.0, smoothstep(1.0 - air.up.w, 1.0 - air.up.w + 0.4, here.r));
    // Small curls only where they can be told apart: far off they would smear.
    if fine {
        let near = 1.0 - smoothstep(3000.0, 9000.0, distance(p.xz, air.eye.xz));
        lumps = mix(lumps, textureSampleLevel(billows, repeat, at * 2.7, 0.0).r, 0.22 * near);
    }
    // Flat bases; the billows heap up the tops and eat into the sides.
    let ceiling = tall * (0.5 + 0.7 * lumps);
    var body = under * smoothstep(0.0, 0.07, height) * smoothstep(ceiling, ceiling * 0.55, height);
    let eaten = (1.0 - lumps) * mix(0.3, 0.7, height);
    body = clamp((body - eaten) / (1.0 - 0.6 * eaten), 0.0, 1.0);
    // Overcast: a sheet with heavier and thinner parts.
    let mottled = smoothstep(0.0, 0.12, height) * smoothstep(0.65, 0.2, height);
    let cover = sheet * mottled * clamp(0.15 + 0.9 * (here.g - 0.3) + 0.5 * (lumps - 0.5), 0.06, 1.0);
    return max(body, cover);
}

// Light left after the way from p towards the sun.
fn lit(p: vec3<f32>) -> f32 {
    var depth = 0.0;
    let steps = max(i32(air.march.y), 1);
    let step_m = LIGHT_REACH_M / f32(steps);
    for (var i = 0; i < steps; i++) {
        let along = step_m * (f32(i) + 0.5);
        depth += density(p + air.sun.xyz * along, false) * step_m;
    }
    let tau = depth * EXTINCTION;
    // A second, weaker term stands for light scattered many times over.
    return max(exp(-tau), 0.35 * exp(-tau * 0.2));
}

// Colour of the clouds along a ray (already weighted) and what shines through.
fn clouds(ray: vec3<f32>, noise: f32) -> vec4<f32> {
    // A clear sky costs nothing.
    if ray.y <= 0.004 || air.up.w < 0.02 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    // The dome is seen as from the ground, however high the camera is.
    let origin = vec3<f32>(air.eye.x, 2.0, air.eye.z);
    let near = BASE / ray.y;
    let far = min(TOP / ray.y, near + 4500.0);
    let fade = exp(-pow(near / CLOUD_FADE_M, 2.0)) * smoothstep(0.004, 0.05, ray.y);
    if fade < 0.01 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let steps = max(i32(air.march.x), 1);
    let stride = (far - near) / f32(steps);
    let towards = dot(ray, air.sun.xyz);
    // Bright rims looking towards the sun.
    let phase = 0.75 + 0.9 * pow(max(towards, 0.0), 6.0) + 0.1 * towards;
    // Low in the sky a march runs for kilometres along the eye and smears what
    // it crosses into upright streaks. There the layer is read once, as the flat
    // sheet it looks like, which lies in level banks.
    let level = 1.0 - smoothstep(LEVEL_FROM, LEVEL_TO, ray.y);
    var through = 1.0;
    var light = vec3<f32>(0.0);
    for (var i = 0; i < steps && level < 1.0; i++) {
        let p = origin + ray * (near + stride * (f32(i) + noise));
        let d = density(p, true);
        if d <= 0.001 {
            continue;
        }
        let height = clamp((p.y - BASE) / (TOP - BASE), 0.0, 1.0);
        var ambient = mix(air.below.rgb, air.above.rgb, smoothstep(0.0, 0.6, height));
        // Heavy with rain, the bellies are darker than the tops.
        ambient *= mix(1.0 - 0.45 * air.weather.x, 1.0, smoothstep(0.0, 0.7, height));
        let shade = lit(p);
        let colour = air.sunlit.rgb * shade * phase + ambient;
        let pass_ = exp(-d * stride * EXTINCTION * mix(NIGHT_BODY, 1.0, air.weather.y));
        light += through * (1.0 - pass_) * colour;
        through *= pass_;
        if through < 0.01 {
            through = 0.0;
            break;
        }
    }
    // A sheet is heavier in some places than in others.
    let patch_ = map_at(ray.xz * (near + 300.0) * 1.7).g;
    light *= 1.0 + air.sun.w * (patch_ - 0.47) * 1.1 * (1.0 - level);
    if level > 0.0 {
        // Heaps have height: they are not squeezed as flat as a sheet would be.
        let on = origin.xz + ray.xz * ((BASE + 300.0) / (ray.y + STANDS_UP));
        let broad = map_at(on);
        let fine = map_at(on * 2.7 + 900.0);
        let layer = clamp(0.15 + 0.9 * (broad.g - 0.3) + 0.7 * (fine.g - 0.5), 0.06, 1.0);
        let edge_at = 1.0 - air.up.w;
        let heap = smoothstep(edge_at - 0.05, edge_at + 0.3, 0.75 * broad.r + 0.25 * fine.r);
        // By night the bodies are thinner, as they are above.
        let cover = 0.88 * max(heap, air.sun.w * layer) * mix(NIGHT_BODY, 1.0, air.weather.y);
        // Thick places show a darker belly.
        let flat_light = air.sunlit.rgb * phase * mix(0.7, 0.22, smoothstep(0.2, 0.9, cover))
            + mix(air.below.rgb, air.above.rgb, 0.35);
        light = mix(light, flat_light * cover, level);
        through = mix(through, 1.0 - cover, level);
    }
    // By night the thin edges take the moon's light and the bodies stay soft.
    let cover = 1.0 - through;
    let edge = 4.0 * cover * (1.0 - cover) * cover + cover * through;
    light += air.sunlit.rgb * edge * (1.0 - air.weather.y)
        * (NIGHT_RIM + NIGHT_RIM_TOWARDS * pow(max(towards, 0.0), 4.0));
    // Far clouds take the colour of the air.
    let veil = 1.0 - exp(-near / 24000.0);
    light = mix(light, air.haze.rgb * (1.0 - through), veil);
    return vec4<f32>(light * fade, 1.0 - (1.0 - through) * fade);
}

fn stars(ray: vec3<f32>) -> vec3<f32> {
    if air.above.w <= 0.0 || ray.y <= 0.0 {
        return vec3<f32>(0.0);
    }
    // The sky turns about the pole, which stands north, as high as the latitude.
    let pole = vec3<f32>(0.0, 0.743, -0.669);
    let c = cos(air.glow.w);
    let s = sin(air.glow.w);
    let d = ray * c + cross(pole, ray) * s + pole * dot(pole, ray) * (1.0 - c);
    let size = abs(d);
    var face = vec2<f32>(d.x, d.y) / d.z;
    var salt = 17.0 * sign(d.z);
    if size.x >= size.y && size.x >= size.z {
        face = vec2<f32>(d.y, d.z) / d.x;
        salt = 41.0 * sign(d.x);
    } else if size.y >= size.z {
        face = vec2<f32>(d.x, d.z) / d.y;
        salt = 73.0 * sign(d.y);
    }
    let grid = face * 70.0;
    let cell = floor(grid);
    let chance = hash(cell + salt);
    if chance.z > 0.22 {
        return vec3<f32>(0.0);
    }
    let centre = cell + 0.15 + 0.7 * chance.xy;
    let apart = length(grid - centre) / 70.0;
    let bright = pow(fract(chance.z * 37.0), 5.0);
    let dot_ = smoothstep(1.3 * air.weather.z, 0.3 * air.weather.z, apart);
    let tint = mix(vec3<f32>(0.8, 0.87, 1.0), vec3<f32>(1.0, 0.92, 0.82), fract(chance.z * 91.0));
    return tint * dot_ * (0.05 + 0.9 * bright) * air.above.w * smoothstep(0.02, 0.15, ray.y);
}

// Optical depth of air that thins with height, from the eye along the way.
fn layer(from_y: f32, to_y: f32, length_: f32, floor_: f32, depth: f32, thick: f32) -> f32 {
    let a = max(from_y - floor_, 0.0) / depth;
    let b = max(to_y - floor_, 0.0) / depth;
    let rise = b - a;
    var mean = exp(-a);
    if abs(rise) > 0.001 {
        mean = (exp(-a) - exp(-b)) / rise;
    }
    return thick * length_ * mean;
}

// Optical depth of the mist along the way: it fills the low ground, thins with
// height and drifts in banks. The banks are gathered along the whole way through
// it; taken where the way ends they would lie on the plain as streaks.
fn mist(ray: vec3<f32>, distance: f32, noise: f32) -> f32 {
    let depth = air.mist.y;
    let top = air.mist.x + 4.0 * depth;
    var from_ = 0.0;
    var to = distance;
    if air.eye.y > top {
        if ray.y >= 0.0 { return 0.0; }
        from_ = (top - air.eye.y) / ray.y;
    } else if ray.y > 0.0 {
        to = min(to, (top - air.eye.y) / ray.y);
    }
    if to <= from_ { return 0.0; }
    // The lowest quality takes one look, as few as there can be.
    let steps = select(MIST_STEPS, 1, air.march.x < 13.0);
    let stride = (to - from_) / f32(steps);
    var banks = 0.0;
    for (var i = 0; i < steps; i++) {
        let p = air.eye.xz + ray.xz * (from_ + stride * (f32(i) + noise));
        banks += textureSampleLevel(cloud_map, repeat, (p + air.drift.xy * 0.2) / BANKS_M, 0.0).g;
    }
    let thick = air.mist.z * mix(0.45, 1.5, smoothstep(0.3, 0.62, banks / f32(steps)));
    return layer(air.eye.y + ray.y * from_, air.eye.y + ray.y * to, to - from_, air.mist.x, depth, thick);
}

// The light of lamps that the wet air between here and `distance` turns towards
// the eye. For one lamp and even air the sum along the way is an angle, so that
// nothing need be marched.
fn halos(ray: vec3<f32>, distance: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let count = i32(air.march.z);
    for (var i = 0; i < count; i++) {
        let to = air.lamps[i].xyz - air.eye.xyz;
        let abreast = dot(to, ray);
        let off = max(length(to - ray * abreast), HALO_CORE_M);
        // Beyond its reach the lamp gives nothing, here as on the ground.
        let edge = clamp(1.0 - off / air.lamps[i].w, 0.0, 1.0);
        let seen = atan((distance - abreast) / off) + atan(abreast / off);
        sum += air.lamplight[i].rgb * (max(seen, 0.0) / off * edge * edge);
    }
    return sum * air.march.w;
}

// A lens gathers a little less light towards the corners.
fn vignette(ndc: vec2<f32>) -> f32 {
    let off = dot(ndc, ndc) * 0.5;
    return 1.0 - VIGNETTE * off * off;
}

// Whether every channel is a number; `x != x` may be optimised away.
fn sound(c: vec4<f32>) -> bool {
    return all((bitcast<vec4<u32>>(c) & vec4<u32>(0x7f800000u)) != vec4<u32>(0x7f800000u));
}

@fragment
fn air_pass(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    var colour = textureSampleLevel(screen, clamped, in.uv, 0.0);
    // One pixel that is no number would be smeared into a black cross by
    // anti-aliasing: take what stands beside it.
    if !sound(colour) {
        let here = vec2<i32>(in.position.xy);
        let most = vec2<i32>(textureDimensions(screen)) - 1;
        colour = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        for (var i = 0; i < 4; i++) {
            let step = vec2<i32>(select(-1, 1, i < 2), select(-1, 1, (i & 1) == 0));
            let beside = textureLoad(screen, clamp(here + step, vec2<i32>(0), most), 0);
            if sound(beside) { colour = beside; break; }
        }
    }
    let depth = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let through_pixel = air.forward.xyz + air.right.xyz * ndc.x + air.up.xyz * ndc.y;
    let ray = normalize(through_pixel);

    if depth <= 0.0 {
        let cloud = clouds(ray, interleaved_noise(in.position.xy, air.forward.w));
        // Haze on the lowest sky, so that land and sky meet softly.
        // Under a closed sheet it stands higher, or far hills would be paler
        // than the sky behind them.
        let closed = max(air.weather.x, 0.9 * air.sun.w);
        let low = exp(-max(ray.y, 0.0) * mix(28.0, 6.0, closed)) * clamp(air.haze.w * 30000.0, 0.0, mix(0.4, 0.97, closed));
        // The moonlit air is kept blue-black; the land stays readable.
        var night = mix(NIGHT_SKY, vec3<f32>(1.0), air.weather.y);
        // Deeper blue overhead by day, against the warm light on the land.
        night *= mix(vec3<f32>(1.0), DEEP_BLUE, air.weather.y * smoothstep(0.02, 0.35, ray.y));
        var sky = (colour.rgb * night + stars(ray)) * cloud.a + cloud.rgb;
        sky = mix(sky, air.haze.rgb, low);
        // Dust or thin cold air over the whole sky, thickest low down.
        let dust = air.weather.w * (0.3 + 0.7 * exp(-max(ray.y, 0.0) * 6.0));
        sky = mix(sky, air.haze.rgb * 1.08, dust) + halos(ray, 1.0e4);
        return vec4<f32>(sky * vignette(ndc), 1.0);
    }

    let at = air.eye.xyz + through_pixel * (air.eye.w / depth);
    let away = at - air.eye.xyz;
    let distance = length(away);
    var rgb = colour.rgb;

    // Cloud shadows: look up the cloud that stands between here and the sun.
    if air.sunlit.w > 0.0 {
        let up = air.sun.xyz * (((BASE + TOP) * 0.4 - at.y) / max(air.sun.y, 0.08));
        // Clouds thin out towards their rims, so their shade has no edge.
        var body = 0.0;
        for (var i = 0; i < 5; i++) {
            let turn = f32(i) * 2.4;
            let here = map_at(at.xz + up.xz + 62.0 * f32(i) * vec2<f32>(cos(turn), sin(turn)));
            body += footprint(here.r + 0.12 * (here.g - 0.45)) * 0.2;
        }
        // An eye gets used to the shade it stands in, and sees it as dark only on
        // the land beyond.
        let used_to = mix(SHADE_ABOUT_EYE, 1.0, smoothstep(40.0, 420.0, distance));
        rgb *= 1.0 - air.sunlit.w * used_to * smoothstep(0.0, 1.0, body);
    }

    // Haze: the depth of the valley.
    // It lies in layers, so that one ridge stands before the next.
    let low_way = max(distance - LOW_AIR_FROM_M, 0.0);
    let low_from = air.eye.y + ray.y * (distance - low_way);
    let thickness = layer(air.eye.y, at.y, distance, 0.0, air.mist.w, air.haze.w)
        + layer(low_from, at.y, low_way, air.mist.x, LOW_AIR_DEPTH_M, air.haze.w * LOW_AIR);
    let veil = vec3<f32>(1.0) - exp(-thickness * HAZE_HUES);
    let towards = pow(max(dot(ray, air.sun.xyz), 0.0), 8.0);
    rgb = mix(rgb, air.haze.rgb + air.glow.rgb * towards, veil);

    if air.mist.z > 0.0 {
        let fog = 1.0 - exp(-mist(ray, distance, interleaved_noise(in.position.xy, air.forward.w)));
        // Lit from above like a cloud, and through by a low sun.
        let white = mix(air.haze.rgb, air.above.rgb + air.sunlit.rgb * 0.35, 0.65);
        rgb = mix(rgb, white + 1.6 * air.glow.rgb * towards, fog * MIST_COVERS);
    }
    rgb += halos(ray, distance);
    // The alpha said how things shine, see light/gloss.wesl; no one asks now.
    return vec4<f32>(rgb * vignette(ndc), 1.0);
}

// One curtain of falling water or snow, `away` metres off.
fn curtain(ray: vec3<f32>, away: f32, seed: f32) -> f32 {
    let snow = air.drift.w;
    let across = length(ray.xz);
    let round = atan2(ray.x, -ray.z);
    let high = ray.y / max(across, 0.2);
    // Cells in angle: narrow and tall for rain, square for flakes.
    let size = mix(vec2<f32>(0.011, 0.11), vec2<f32>(0.017, 0.017), snow) * (0.7 + seed * 0.12);
    var p = vec2<f32>(round - 0.1 * high * (1.0 - snow), high) / size;
    p.y += air.drift.z / size.y * (1.0 - 0.14 * seed);
    p.x += snow * 0.6 * sin(air.right.w * 0.9 + p.y * 0.7 + seed * 5.0);
    // Each column falls at its own phase.
    let column = floor(p.x);
    p.y += hash(vec2<f32>(column, seed * 13.0)).x * 7.0;
    let cell = floor(p);
    let chance = hash(cell + seed * 91.7);
    if chance.z > air.weather.x * 0.5 {
        return 0.0;
    }
    let local = (p - cell) - vec2<f32>(0.2 + 0.6 * chance.x, 0.3 + 0.4 * chance.y);
    let metric = local * size;
    let pixel = air.weather.z;
    if snow > 0.5 {
        return smoothstep(pixel * (1.6 + 1.4 / (1.0 + away * 0.05)), 0.0, length(metric));
    }
    let thin = smoothstep(pixel * 0.9, 0.0, abs(metric.x));
    return thin * smoothstep(0.3, 0.0, abs(local.y));
}

@fragment
fn rain_pass(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(screen, clamped, in.uv, 0.0);
    if air.weather.x <= 0.0 {
        return colour;
    }
    let depth = textureLoad(depth_texture, vec2<i32>(in.position.xy), 0);
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let through_pixel = air.forward.xyz + air.right.xyz * ndc.x + air.up.xyz * ndc.y;
    let ray = normalize(through_pixel);
    var reach = 1.0e9;
    if depth > 0.0 {
        reach = length(through_pixel) * (air.eye.w / depth);
    }
    var cover = 0.0;
    var away = 6.0;
    for (var i = 0; i < 4; i++) {
        if away < reach {
            cover += curtain(ray, away, f32(i) + 1.0) * (1.0 - 0.17 * f32(i));
        }
        away *= 2.6;
    }
    let snow = air.drift.w;
    let bright = (0.08 + 0.55 * air.weather.y) * mix(vec3<f32>(0.8, 0.86, 0.95), vec3<f32>(1.25), snow);
    let rgb = mix(colour.rgb, bright, min(cover, 1.0) * mix(0.24, 0.8, snow));
    return vec4<f32>(rgb, colour.a);
}
