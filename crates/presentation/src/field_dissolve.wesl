import resonance_presentation::fullscreen_vertex_shader::FullscreenVertexOutput;
struct Settings { opacity: vec4<f32> };
@group(0) @binding(0) var captured: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> settings: Settings;
fn previous_scene(in: FullscreenVertexOutput) -> vec4<f32> {
    let uv = (in.uv - vec2<f32>(0.5)) * settings.opacity.zw + vec2<f32>(0.5);
    return textureSampleLevel(captured, linear_sampler, uv, 0.);
}
@fragment
fn dissolve(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(previous_scene(in).rgb, settings.opacity.x);
}
@fragment
fn battle_trail(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let previous = previous_scene(in);
    return vec4<f32>(previous.rgb, previous.a * settings.opacity.x);
}
