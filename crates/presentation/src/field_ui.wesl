import resonance_presentation::native_frame::{
    get_world_from_local, mesh2d_position_local_to_world, mesh2d_position_world_to_clip,
};
struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @if(GLYPH_PATTERN)
    @location(3) pattern_uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @if(CLAMP_UI_ATLAS)
    @location(5) atlas_bounds: vec4<f32>,
};
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @if(MULTISAMPLED_UI)
    @interpolate(perspective, sample)
    @location(0) world_position: vec4<f32>,
    @if(CENTROID_UI)
    @interpolate(perspective, centroid)
    @location(0) world_position: vec4<f32>,
    @if(!(MULTISAMPLED_UI || CENTROID_UI))
    @location(0) world_position: vec4<f32>,
    @if(MULTISAMPLED_UI)
    @interpolate(perspective, sample)
    @location(2) uv: vec2<f32>,
    @if(CENTROID_UI)
    @interpolate(perspective, centroid)
    @location(2) uv: vec2<f32>,
    @if(!(MULTISAMPLED_UI || CENTROID_UI))
    @location(2) uv: vec2<f32>,
    @if(GLYPH_PATTERN && MULTISAMPLED_UI)
    @interpolate(perspective, sample)
    @location(3) pattern_uv: vec2<f32>,
    @if(GLYPH_PATTERN && CENTROID_UI)
    @interpolate(perspective, centroid)
    @location(3) pattern_uv: vec2<f32>,
    @if(GLYPH_PATTERN && !(MULTISAMPLED_UI || CENTROID_UI))
    @location(3) pattern_uv: vec2<f32>,
    @if(MULTISAMPLED_UI)
    @interpolate(perspective, sample)
    @location(4) color: vec4<f32>,
    @if(CENTROID_UI)
    @interpolate(perspective, centroid)
    @location(4) color: vec4<f32>,
    @if(!(MULTISAMPLED_UI || CENTROID_UI))
    @location(4) color: vec4<f32>,
    @if(CLAMP_UI_ATLAS)
    @interpolate(flat)
    @location(5) atlas_bounds: vec4<f32>,
};
@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = mesh2d_position_local_to_world(
        get_world_from_local(vertex.instance_index), vec4(vertex.position, 1.0));
    out.position = mesh2d_position_world_to_clip(out.world_position);
    out.uv = vertex.uv;
    @if(GLYPH_PATTERN)
    out.pattern_uv = vertex.pattern_uv;
    out.color = vertex.color;
    @if(CLAMP_UI_ATLAS)
    out.atlas_bounds = vertex.atlas_bounds;
    return out;
}
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var source: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var source_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var frame_mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var frame_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var color_mask: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var color_sampler: sampler;
struct CoverageQuad {
    rect: vec4<f32>,
    uv: vec4<f32>,
    properties: vec4<f32>,
};
struct Coverage {
    count: vec4<u32>,
    quads: array<CoverageQuad, 64>,
};
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var<uniform> coverage: Coverage;
fn cell_uv(uv: vec2<f32>, bounds: vec4<f32>, size: vec2<u32>) -> vec2<f32> {
    let lower = min(bounds.xy, bounds.zw);
    let upper = max(bounds.xy, bounds.zw);
    let inset = min(0.5 / vec2<f32>(size), (upper - lower) * 0.5);
    return clamp(uv, lower + inset, upper - inset);
}
@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let point = vec2(in.world_position.x + 320.0, 240.0 - in.world_position.y);
    @if(SKIT_PORTRAIT) {
        if any(point < vec2(0.0)) || any(point >= vec2(640.0, 480.0)) {
            discard;
        }
    }
    for (var i = 0u; i < coverage.count.x; i += 1u) {
        let quad = coverage.quads[i];
        let lower = min(quad.rect.xy, quad.rect.zw);
        let upper = max(quad.rect.xy, quad.rect.zw);
        if all(point >= lower) && all(point < upper) {
            let uv = mix(quad.uv.xy, quad.uv.zw, (point - quad.rect.xy) / (quad.rect.zw - quad.rect.xy));
            var alpha = 0.0;
            if quad.properties.x > 1.5 {
                alpha = 1.0;
            } else if quad.properties.x < 0.5 {
                let at = cell_uv(uv, quad.uv, textureDimensions(frame_mask));
                alpha = textureSampleLevel(frame_mask, frame_sampler, at, 0.0).a;
            } else {
                let at = cell_uv(uv, quad.uv, textureDimensions(color_mask));
                alpha = textureSampleLevel(color_mask, color_sampler, at, 0.0).a;
            }
            if alpha * quad.properties.y >= 0.5 / 255.0 {
                discard;
            }
        }
    }
    var raster = in.color;
    var uv = in.uv;
    @if(CLAMP_UI_ATLAS) {
        uv = cell_uv(uv, in.atlas_bounds, textureDimensions(source));
    }
    var sampled = textureSample(source, source_sampler, uv);
    // Apply the channel swap to texture and raster inputs.
    @if(RED_CHANNEL) {
        sampled = sampled.rrra;
        raster = raster.rrra;
    }
    @if(OPAQUE_IMAGE)
    sampled.a = 1.0;
    let base = sampled * raster;
    // Composite the translucent pattern over the colored glyph in one draw.
    @if(GLYPH_PATTERN) {
        let pattern = textureSample(source, source_sampler, in.pattern_uv);
        let pattern_alpha = sampled.a * (64.0 / 255.0);
        let base_alpha = base.a * (1.0 - pattern_alpha);
        let alpha = pattern_alpha + base_alpha;
        let color = (pattern.rgb * pattern_alpha + base.rgb * base_alpha) / max(alpha, 0.000001);
        return vec4(color, alpha);
    }

    @else
    return base;
}
