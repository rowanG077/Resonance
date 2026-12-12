// The authored channel mask survives a fixed GPU layout. Missing UVs and color
// retain their original shader semantics; padding does not create texture inputs.
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // Field surfaces carry world XYZ. World surfaces carry shadow UV, shadow depth and view depth.
    @location(0) world_position: vec4<f32>,
    @if(!WORLD_SURFACE)
    @location(1) world_normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @if(VERTEX_UVS_B)
    @location(3) uv_b: vec2<f32>,
    @if(VERTEX_COLORS)
    @location(5) color: vec4<f32>,
    @location(8) @interpolate(flat) channels: u32,
    @location(11) @interpolate(flat) material_slot: u32,
    @if(WORLD_SURFACE)
    @location(9) @interpolate(flat) material_tint: vec4<f32>,
    @if(WORLD_SURFACE && CLAMP_COLOR)
    @location(10) @interpolate(flat) material_alpha: f32,
}
