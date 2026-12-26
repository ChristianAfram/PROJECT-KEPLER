// Space behind the planet: the air's rim, the stars and the sun's glare. Drawn
// wherever nothing else was.

import bevy_pbr::render::mesh_view_bindings::view;
import kepler_view::globe::air::{develop, hash3, hit, scatter, sun_way, Air, GROUND};

struct Vertex {
    @location(0) position: vec3<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) way: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Out {
    let clip = view.clip_from_world * vec4<f32>(view.world_position + in.position, 1.0);
    // The farthest depth there is.
    return Out(vec4<f32>(clip.xy, 0.0, clip.w), in.position);
}

// One star at most in each small cube of directions.
fn stars(way: vec3<f32>, cells: f32, share: f32) -> vec3<f32> {
    let at = way * cells;
    let cell = floor(at);
    let chance = hash3(cell);
    if chance > share {
        return vec3<f32>(0.0);
    }
    let middle = cell + 0.25 + 0.5 * vec3<f32>(
        hash3(cell + 7.0),
        hash3(cell + 13.0),
        hash3(cell + 29.0),
    );
    let pixel = length(fwidth(at));
    let dot_ = smoothstep(1.3 * pixel, 0.0, length(cross(way, normalize(middle))) * cells);
    let bright = pow(hash3(cell + 41.0), 6.0) * 0.9 + 0.05;
    let tint = mix(vec3<f32>(0.75, 0.83, 1.0), vec3<f32>(1.0, 0.86, 0.68), hash3(cell + 53.0));
    return tint * dot_ * bright;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let way = normalize(in.way);
    let origin = view.world_position;
    let ground = hit(origin, way, GROUND);
    var light = vec3<f32>(0.0);
    var through = vec3<f32>(1.0);
    var reach = 1.0e7;
    if ground.y > ground.x && ground.x > 0.0 {
        reach = ground.x;
    }
    let air: Air = scatter(origin, way, reach);
    light = air.light;
    through = air.through;
    if reach == 1.0e7 {
        let space = stars(way, 190.0, 0.022) * 0.45 + stars(way, 420.0, 0.02) * 0.16;
        // A glowing sky drowns them, as it does for a camera.
        let drowned = clamp(1.0 - 6.0 * dot(light, vec3<f32>(0.33)), 0.0, 1.0);
        let towards = max(dot(way, sun_way()), 0.0);
        let glare = vec3<f32>(1.0, 0.93, 0.82)
            * (pow(towards, 4000.0) * 8.0 + pow(towards, 200.0) * 0.12);
        light += (space * drowned + glare) * through;
    }
    return vec4<f32>(develop(light, in.position.xy), 1.0);
}
