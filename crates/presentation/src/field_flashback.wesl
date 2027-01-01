import resonance_presentation::fullscreen_vertex_shader::FullscreenVertexOutput;
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var border: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

@fragment
fn flashback(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureSampleLevel(scene, linear_sampler, in.uv, 0.);
    // Quantize red to five bits before mixing it into all three channels.
    let red = u32(round(clamp(color.r, 0., 1.) * 255.)) >> 3u;
    let gray = f32((red << 3u) | (red >> 2u)) / 255.;
    let toned = mix(color.rgb, vec3<f32>(gray), 176. / 255.);
    // The frame artwork extends 16 authored pixels beyond each screen edge.
    let uv = (in.uv * vec2<f32>(640., 480.) + vec2<f32>(16.)) / vec2<f32>(672., 512.);
    let edge = textureSampleLevel(border, linear_sampler, uv, 0.);
    return vec4<f32>(mix(toned, edge.rgb, edge.a * (128. / 255.)), color.a);
}
