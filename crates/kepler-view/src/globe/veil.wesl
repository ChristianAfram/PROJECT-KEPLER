// The planet's picture over the village's. It gives way from the village outwards, and
// nowhere at once.
import bevy_ui_render::ui_vertex_output::UiVertexOutput;

// Its share; where the village lies in it; its breadth over its height.
@group(1) @binding(0) var<uniform> at: vec4<f32>;
@group(1) @binding(1) var planet: texture_2d<f32>;
@group(1) @binding(2) var planet_sampler: sampler;

@fragment
fn fragment(in: UiVertexOutput) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(planet, planet_sampler, in.uv, 0.0).rgb;
    let off = (in.uv - at.yz) * vec2(at.w, 1.0);
    let far = smoothstep(0.0, 1.1, length(off));
    // At 1 all is the planet's, at 0 nothing, and the village is a step ahead.
    let share = clamp(1.6 * at.x - 0.6 * (1.0 - far), 0.0, 1.0);
    return vec4(colour, share * share * (3.0 - 2.0 * share));
}
