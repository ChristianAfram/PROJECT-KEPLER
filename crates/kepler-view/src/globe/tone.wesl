// The picture of the village's own camera, said once more for the planet's ground:
// what `sky::Seen` tells of its sun, sky, air and eye, and the curve it shows them by.

// AgX as Bevy has it in a table, here as the curve fitted to it by B. Wrensch (MIT).
fn agx(linear: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104),
    );
    let outset = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116),
    );
    let log = clamp(log2(max(inset * linear, vec3<f32>(1e-10))), vec3<f32>(-12.47393), vec3<f32>(4.026069));
    let x = (log + 12.47393) / (4.026069 + 12.47393);
    let x2 = x * x;
    let x4 = x2 * x2;
    let curve = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
    return pow(max(outset * curve, vec3<f32>(0.0)), vec3<f32>(2.2));
}

// How much of the haze lies between the eye and a point, both in metres above the
// square; as `layer` in sky/air.wesl.
fn hazed(eye: f32, at: f32, away: f32, height: f32, thick: f32) -> f32 {
    let a = max(eye, 0.0) / height;
    let b = max(at, 0.0) / height;
    var mean = exp(-a);
    if abs(b - a) > 0.001 {
        mean = (exp(-a) - exp(-b)) / (b - a);
    }
    return 1.0 - exp(-thick * away * mean);
}

// `curve` is the power, gain and lift of Bevy's grade.
fn shown(light: vec3<f32>, saturation: f32, curve: vec3<f32>) -> vec3<f32> {
    let turned = pow(max(light * curve.y + curve.z, vec3<f32>(0.0)), vec3<f32>(curve.x));
    let colour = agx(turned);
    let grey = dot(colour, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(grey), colour, saturation), vec3<f32>(0.0), vec3<f32>(1.0));
}
