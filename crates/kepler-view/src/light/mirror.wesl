// What wet ground, still water and window panes mirror of the picture itself.
// Where a ray from them meets something on the screen, the sky that the lighting
// has put there gives way to it. See mirror.rs; materials mark themselves with
// gloss.wesl.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Mirror {
    eye: vec4<f32>,      // xyz, near plane
    forward: vec4<f32>,  // xyz, frame number
    right: vec4<f32>,    // xyz times the tangent of half the width, steps
    up: vec4<f32>,       // xyz times the tangent of half the height, brightness of
                         // the mirrored sky in the picture
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var clamped: sampler;
@group(0) @binding(2) var depth_texture: texture_depth_2d;
@group(0) @binding(3) var normals: texture_2d<f32>;
@group(0) @binding(4) var sky: texture_cube<f32>;
@group(0) @binding(5) var<uniform> mirror: Mirror;

// The least share of mirrored light worth a search.
const FAINT: f32 = 0.015;
// A ray is followed this many times as far as the eye is away, at least and at
// most so many metres.
const REACH: f32 = 0.9;
const REACH_M: vec2<f32> = vec2<f32>(12.0, 160.0);
// Each step is this much longer than the last.
const GROWS: f32 = 1.22;
const HALVINGS: i32 = 4;
// Over this share of the picture's edge the mirrored picture gives way to sky.
const EDGE: f32 = 0.09;

// Across, up (both as uv) and how far along the view.
fn on_screen(at: vec3<f32>) -> vec3<f32> {
    let off = at - mirror.eye.xyz;
    let deep = dot(off, mirror.forward.xyz);
    let x = dot(off, mirror.right.xyz) / (dot(mirror.right.xyz, mirror.right.xyz) * deep);
    let y = dot(off, mirror.up.xyz) / (dot(mirror.up.xyz, mirror.up.xyz) * deep);
    return vec3<f32>(0.5 + 0.5 * x, 0.5 - 0.5 * y, deep);
}

// How far along the view the picture lies there; the sky is endless.
fn deep_at(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_texture));
    let depth = textureLoad(depth_texture, vec2<i32>(uv * size), 0);
    return select(1.0e9, mirror.eye.w / depth, depth > 0.0);
}

fn noise(p: vec2<f32>, frame: f32) -> f32 {
    let q = p + 5.588238 * (frame % 64.0);
    return fract(52.9829189 * fract(dot(q, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let here = vec2<i32>(in.position.xy);
    let colour = textureLoad(screen, here, 0);
    let share = 1.0 - colour.a;
    let depth = textureLoad(depth_texture, here, 0);
    if share < FAINT || depth <= 0.0 {
        return vec4<f32>(colour.rgb, 1.0);
    }
    let ndc = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
    let through = mirror.forward.xyz + mirror.right.xyz * ndc.x + mirror.up.xyz * ndc.y;
    let at = mirror.eye.xyz + through * (mirror.eye.w / depth);
    let away = distance(at, mirror.eye.xyz);
    let ray = normalize(through);
    let normal = normalize(textureLoad(normals, here, 0).xyz * 2.0 - 1.0);
    let bounced = reflect(ray, normal);

    let steps = i32(mirror.right.w);
    let reach = clamp(away * REACH, REACH_M.x, REACH_M.y);
    // The first step, for all to add up to the reach.
    let first = reach * (GROWS - 1.0) / (pow(GROWS, f32(steps)) - 1.0);
    let start = at + normal * (0.01 + 0.002 * away);
    var stride = first;
    var along = first * noise(in.position.xy, mirror.forward.w);
    var before = 0.0;
    var found = false;
    for (var i = 0; i < steps; i++) {
        let p = on_screen(start + bounced * along);
        if p.z <= mirror.eye.w || any(p.xy < vec2<f32>(0.0)) || any(p.xy > vec2<f32>(1.0)) {
            break;
        }
        let behind = p.z - deep_at(p.xy);
        // Behind it, but not so far that the ray may have passed at its back.
        if behind > 0.0 && behind < stride * 1.5 + 0.3 {
            found = true;
            break;
        }
        before = along;
        stride *= GROWS;
        along += stride;
    }
    if !found {
        return vec4<f32>(colour.rgb, 1.0);
    }
    var far = along;
    for (var i = 0; i < HALVINGS; i++) {
        let middle = 0.5 * (before + far);
        let p = on_screen(start + bounced * middle);
        if p.z > deep_at(p.xy) { far = middle; } else { before = middle; }
    }
    let last = on_screen(start + bounced * far);
    let hit = last.xy;
    // Where they meet the ray is as deep as what is seen; where it only passes behind
    // a rail it is not, and what the rail hides is not known.
    let gap = last.z - deep_at(hit);
    let meets = 1.0 - smoothstep(0.12 * stride + 0.1, 0.25 * stride + 0.3, gap);
    let edge = min(min(hit.x, 1.0 - hit.x), min(hit.y, 1.0 - hit.y));
    let sure = smoothstep(0.0, EDGE, edge) * smoothstep(reach, 0.7 * reach, far) * meets;
    let seen = textureSampleLevel(screen, clamped, hit, 0.0).rgb;
    // The cube is left-handed.
    let was = textureSampleLevel(sky, clamped, bounced * vec3<f32>(1.0, 1.0, -1.0), 0.0).rgb * mirror.up.w;
    // A single glint seen in a puddle must not sparkle.
    let instead = min(seen, vec3<f32>(4.0)) - was;
    return vec4<f32>(max(colour.rgb + share * sure * instead, vec3<f32>(0.0)), 1.0);
}
