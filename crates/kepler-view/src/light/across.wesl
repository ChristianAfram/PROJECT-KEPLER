// What a transparent surface mirrors of the land behind it: a ray is followed
// over the depth of the opaque picture, as in mirror.wesl, but from within the
// material, which knows its own ripples.

@if(VIEW_TRANSMISSION_TEXTURE && DEPTH_PREPASS && !MULTISAMPLED)
import bevy_pbr::render::{
    mesh_view_bindings::{
        depth_prepass_texture, globals, view, view_transmission_sampler, view_transmission_texture,
    },
    view_transformations::{depth_ndc_to_view_z, ndc_to_uv, position_world_to_ndc},
};

const STEPS: i32 = 18;
const GROWS: f32 = 1.3;
const HALVINGS: i32 = 4;
const EDGE: f32 = 0.09;

// How far along the view something stands, by the depth it has.
@if(VIEW_TRANSMISSION_TEXTURE && DEPTH_PREPASS && !MULTISAMPLED)
fn deep_at(uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(depth_prepass_texture));
    let depth = textureLoad(depth_prepass_texture, vec2<i32>(uv * size), 0);
    return select(1.0e9, -depth_ndc_to_view_z(max(depth, 1.0e-9)), depth > 0.0);
}

// The light that comes back along `ray` from `start`, and how sure that is.
@if(VIEW_TRANSMISSION_TEXTURE && DEPTH_PREPASS && !MULTISAMPLED)
fn seen_along(start: vec3<f32>, ray: vec3<f32>, reach: f32, pixel: vec2<f32>) -> vec4<f32> {
    let shift = pixel + 5.588238 * f32(globals.frame_count % 64u);
    let noise = fract(52.9829189 * fract(dot(shift, vec2<f32>(0.06711056, 0.00583715))));
    var stride = reach * (GROWS - 1.0) / (pow(GROWS, f32(STEPS)) - 1.0);
    var along = stride * (0.5 + noise);
    var before = 0.0;
    var found = false;
    for (var i = 0; i < STEPS; i++) {
        let ndc = position_world_to_ndc(start + ray * along);
        let uv = ndc_to_uv(ndc.xy);
        if ndc.z <= 0.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
            break;
        }
        let behind = -depth_ndc_to_view_z(ndc.z) - deep_at(uv);
        if behind > 0.0 && behind < stride * 1.5 + 0.3 {
            found = true;
            break;
        }
        before = along;
        stride *= GROWS;
        along += stride;
    }
    if !found {
        return vec4<f32>(0.0);
    }
    var far = along;
    for (var i = 0; i < HALVINGS; i++) {
        let middle = 0.5 * (before + far);
        let ndc = position_world_to_ndc(start + ray * middle);
        if -depth_ndc_to_view_z(ndc.z) > deep_at(ndc_to_uv(ndc.xy)) { far = middle; } else { before = middle; }
    }
    let last = position_world_to_ndc(start + ray * far);
    let hit = ndc_to_uv(last.xy);
    // Where they meet the ray is as deep as what is seen; where it only passes behind
    // a rail it is not, and what the rail hides is not known.
    let gap = -depth_ndc_to_view_z(last.z) - deep_at(hit);
    let meets = 1.0 - smoothstep(0.12 * stride + 0.1, 0.25 * stride + 0.3, gap);
    let edge = min(min(hit.x, 1.0 - hit.x), min(hit.y, 1.0 - hit.y));
    let sure = smoothstep(0.0, EDGE, edge) * smoothstep(reach, 0.7 * reach, far) * meets;
    let seen = textureSampleLevel(view_transmission_texture, view_transmission_sampler, hit, 0.0).rgb;
    return vec4<f32>(min(seen, vec3<f32>(4.0)), sure);
}

@else
fn seen_along(start: vec3<f32>, ray: vec3<f32>, reach: f32, pixel: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(0.0);
}
