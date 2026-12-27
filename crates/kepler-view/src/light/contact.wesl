// What stands near shuts off more of the sky than the screen can tell: the
// occlusion that Bevy measures from the depth of the picture misses what is
// hidden behind the first surface. By day it is deepened, for the dark under
// eaves, about feet and barrels, and along the foot of walls, which is all the
// shape there is under a cloud. A low sun rakes shape out of things by itself.

import bevy_pbr::render::mesh_view_bindings::lights;

const DEEPER: f32 = 0.9;

// 0 under a low sun and by night, 1 by day.
fn high_sun() -> f32 {
    if lights.n_directional_lights == 0u {
        return 0.0;
    }
    return smoothstep(0.15, 0.45, lights.directional_lights[0].direction_to_light.y);
}

fn deepened(occlusion: vec3<f32>) -> vec3<f32> {
    return pow(max(occlusion, vec3<f32>(0.001)), vec3<f32>(1.0 + DEEPER * high_sun()));
}
