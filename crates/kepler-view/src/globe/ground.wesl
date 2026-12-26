// The ground and the water of the planet. Its pictures are made in patch.rs.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::{globals, view},
    view_transformations::position_world_to_clip,
};
import kepler_view::globe::air::{
    develop, grain, noise3, scatter, sun_way, sunlight, turned, Air, GROUND, SUN,
};

struct Ground {
    // Shares of spring, summer, autumn and winter.
    season: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> ground: Ground;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var albedo: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var clamped: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var leans: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var climate: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var clouds: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var smoothly: sampler;

struct Vertex {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vertex(in: Vertex) -> Out {
    let model = mesh_functions::get_world_from_local(in.instance);
    let world = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(in.position, 1.0));
    return Out(position_world_to_clip(world.xyz), world.xyz, in.uv);
}

// Where clouds stand, as in cloud.wesl.
const CLOUD_HEIGHT: f32 = 14.0;

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let colour = textureSample(albedo, clamped, in.uv);
    let lean = textureSample(leans, clamped, in.uv);
    let warmth = textureSample(climate, clamped, in.uv) * 80.0 - 40.0;
    let up = normalize(in.world);
    let sun = sun_way();
    let eye = in.world - view.world_position;
    let off = length(eye);
    let view_way = eye / off;
    // Kilometres a pixel covers on the ground.
    let pixel = max(length(fwidth(in.world)) * 0.7, 1e-4);
    let water = smoothstep(0.3, 0.7, colour.a);
    let fine = grain(in.world, 9.0, pixel);
    let finer = grain(in.world, 1.1, pixel);

    var normal = normalize(up + (lean.rgb - 0.5));
    var base = colour.rgb;
    base *= mix(1.0 + 0.22 * fine + 0.2 * finer, 1.0, water);
    let bump = vec3<f32>(
        grain(in.world + vec3<f32>(31.0, 0.0, 0.0), 3.0, pixel),
        grain(in.world + vec3<f32>(0.0, 47.0, 0.0), 3.0, pixel),
        grain(in.world + vec3<f32>(0.0, 0.0, 59.0), 3.0, pixel),
    );
    normal = normalize(normal + (bump - up * dot(bump, up)) * 0.14 * (1.0 - water));

    // Snow by today's warmth; it holds less on steep sides.
    let warm = dot(warmth, ground.season);
    let steep = 1.0 - dot(normal, up);
    let ragged = grain(in.world, 34.0, pixel);
    // Close enough to see it, snow is blown off the crests and the steep faces
    // and stays in the hollows.
    let close = smoothstep(1.6, 0.6, pixel);
    let exposed = (lean.a - 0.5) * (1.0 - water) * close;
    let patchy = grain(in.world + vec3<f32>(13.0), 5.0, pixel);
    var lying = smoothstep(
        0.5,
        -4.5,
        warm + 4.0 * ragged + 3.0 * fine - 45.0 * steep + 15.0 * exposed + 4.0 * patchy * close,
    );
    lying *= 1.0 - 0.9 * close * smoothstep(0.035, 0.11, steep + 0.02 * patchy);
    let ice = smoothstep(-3.5, -9.0, warm + 7.0 * ragged + 3.0 * fine) * water;
    let snow = lying * (1.0 - water);
    let drifts = grain(in.world, 150.0, pixel);
    let folds = grain(in.world + vec3<f32>(71.0), 40.0, pixel);
    let white = vec3<f32>(0.66, 0.70, 0.76)
        * (1.0 + 0.09 * drifts + 0.08 * folds + 0.07 * fine + 0.06 * finer);
    // Ice and drifts have a shape of their own.
    let swells = vec3<f32>(
        noise3(in.world / 23.0),
        noise3(in.world / 23.0 + vec3<f32>(5.0)),
        noise3(in.world / 23.0 + vec3<f32>(11.0)),
    );
    let frozen = max(lying * (1.0 - water), smoothstep(-3.5, -9.0, warm) * water);
    normal = normalize(normal + (swells - up * dot(swells, up)) * 0.05 * frozen);
    base = mix(base, white, snow * 0.94);
    // Pack ice with dark leads between the floes.
    let lead = smoothstep(0.05, 0.0, abs(grain(in.world, 45.0, pixel)));
    base = mix(base, white * 0.86, ice * (1.0 - 0.6 * lead));
    let open = water * (1.0 - ice);

    let noon = dot(up, sun);
    // The shadow lies where the sun would pass through the clouds.
    let behind = up * GROUND + sun * (CLOUD_HEIGHT / max(noon, 0.25));
    let cover = textureSample(clouds, smoothly, turned(normalize(behind), globals.time)).r;
    let shade = 1.0 - 0.55 * cover * smoothstep(20.0, 60.0, length(view.world_position) - GROUND);
    let direct = sunlight(up * (GROUND + 0.5)) * SUN * shade;
    let sky = vec3<f32>(0.14, 0.18, 0.27) * smoothstep(-0.18, 0.35, noon) * (0.7 + 0.3 * shade);
    let towards = max(dot(normal, sun), 0.0) * smoothstep(-0.05, 0.08, noon);
    var light = base * (direct * towards * 0.82 + sky);
    // The night side by moon and stars, so that the lands are still there.
    light += base * vec3<f32>(0.0035, 0.005, 0.009);

    if open > 0.0 {
        // A sea rough with waves: the sun's picture is a broad bright patch.
        let swell = vec3<f32>(
            noise3(in.world / 37.0),
            noise3(in.world / 37.0 + vec3<f32>(9.0)),
            noise3(in.world / 37.0 + vec3<f32>(21.0)),
        ) * 0.035 + bump * 0.05;
        let face = normalize(up + swell - up * dot(swell, up));
        let half = normalize(sun - view_way);
        let rough = 0.24 + 0.09 * grain(in.world, 130.0, pixel) + 0.05 * grain(in.world, 17.0, pixel);
        let a2 = rough * rough * rough * rough;
        let nh = max(dot(face, half), 0.0);
        let spread = nh * nh * (a2 - 1.0) + 1.0;
        let lobe = a2 / (3.14159 * spread * spread);
        let nv = max(dot(face, -view_way), 0.05);
        let mirror = 0.02 + 0.98 * pow(1.0 - max(dot(half, -view_way), 0.0), 5.0);
        let glint = direct * lobe * mirror / (4.0 * nv) * smoothstep(0.0, 0.1, noon);
        let back = 0.02 + 0.55 * pow(1.0 - max(dot(up, -view_way), 0.0), 5.0);
        light += (min(glint, vec3<f32>(1.7)) * 0.75 + sky * back * 1.3) * open;
    }

    let air: Air = scatter(view.world_position, view_way, off);
    let seen = light * air.through + air.light;
    return vec4<f32>(develop(seen, in.position.xy), 1.0);
}
