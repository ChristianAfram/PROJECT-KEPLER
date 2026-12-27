// How a surface tells the mirror pass (mirror.wesl) that it shines. Opaque
// things leave the alpha of the picture unused: 1 there is dull, less is the
// share of the mirrored light that `apply_pbr_lighting` has given it.

import bevy_pbr::render::{
    pbr_lighting::{EnvBRDFApprox, F_AB},
    pbr_types::PbrInput,
};

// Smoother than the first a face mirrors sharply; rougher than the second its
// mirror is so broad that the sky alone will do.
const SHARP: f32 = 0.12;
const BROAD: f32 = 0.42;

fn dullness(pbr: PbrInput) -> f32 {
    let rough = pbr.material.perceptual_roughness;
    if rough >= BROAD {
        return 1.0;
    }
    let facing = max(dot(pbr.N, pbr.V), 0.0001);
    let f0 = 0.16 * pbr.material.reflectance * pbr.material.reflectance;
    let share = EnvBRDFApprox(f0, F_AB(rough, facing)) * pbr.specular_occlusion;
    return 1.0 - clamp(share.g * smoothstep(BROAD, SHARP, rough), 0.0, 1.0);
}
