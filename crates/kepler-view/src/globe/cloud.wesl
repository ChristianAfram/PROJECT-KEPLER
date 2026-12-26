// A thin layer of cloud that turns slowly. Where it stands is baked in
// clouds.rs from the sim's rain; the shapes are decoration.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};
import kepler_view::globe::air::{
    develop, grain, scatter, sun_way, sunlight, turned, Air, GROUND, SUN,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var clouds: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var smoothly: sampler;

const CLOUD_HEIGHT: f32 = 14.0;

struct Vertex {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Out {
    let model = mesh_functions::get_world_from_local(in.instance);
    let world = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(in.position, 1.0));
    return Out(position_world_to_clip(world.xyz), world.xyz);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let up = normalize(in.world);
    // Exactly on the layer, not on the flat triangle.
    let at = up * (GROUND + CLOUD_HEIGHT);
    let sun = sun_way();
    let eye = at - view.world_position;
    let off = length(eye);
    let way = eye / off;
    let pixel = max(length(fwidth(in.world)) * 0.7, 1e-4);
    let turn = turned(up, globals.time);
    let here = textureSample(clouds, smoothly, turn);
    let toward = textureSample(clouds, smoothly, turned(normalize(at + sun * 12.0), globals.time));
    let body = turn * GROUND;
    let ragged = grain(body, 24.0, pixel) * 0.75 + grain(body, 5.0, pixel) * 0.45;
    var cover = clamp(here.r + ragged * smoothstep(0.02, 0.35, here.r) * 0.55, 0.0, 1.0);
    // Nearer than the layer is high it is no ceiling but gone.
    let height = length(view.world_position) - GROUND;
    cover *= smoothstep(22.0, 90.0, height);

    let noon = dot(up, sun);
    let shaded = clamp(1.0 - 0.75 * max(toward.r - here.r, 0.0) - 0.18 * here.g, 0.35, 1.0);
    let direct = sunlight(at) * SUN * smoothstep(-0.12, 0.25, noon) * (0.25 + 0.75 * max(noon, 0.0));
    let sky = vec3<f32>(0.16, 0.24, 0.40) * smoothstep(-0.2, 0.3, noon);
    let white = 0.62 + 0.16 * here.g + 0.08 * ragged;
    let light = white * (direct * shaded * 0.82 + sky * 0.9) + vec3<f32>(0.002, 0.003, 0.005);
    let air: Air = scatter(view.world_position, way, off);
    let seen = light * air.through + air.light;
    let alpha = cover * 0.93;
    return vec4<f32>(develop(seen, in.position.xy) * alpha, alpha);
}
