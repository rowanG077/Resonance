import resonance_presentation::surface_vertex::VertexOutput;
import resonance_presentation::native_frame::{view, environment};
@if(WORLD_SURFACE)
import resonance_presentation::surface_bindings::{shadow_texture, shadow_sampler};
@if(!WORLD_SURFACE)
import resonance_presentation::native_frame::position_world_to_view;
@if(NATIVE_IMMEDIATE_SLOT)
import resonance_presentation::native_frame::native_immediate;
import resonance_presentation::surface_bindings::{surface_data, sample_primary, sample_secondary, tev_input, surface_uv, color_texture, multiply_texture};
@if(!WORLD_SURFACE)
import resonance_presentation::surface_bindings::sample_toon;
@if(CLAMP_COLOR)
import resonance_presentation::effect_color::dithered_bytes;
@if(VERTEX_NORMALS && !WORLD_SURFACE)
import resonance_presentation::surface_lighting::{unit_vector, per_pixel_toon, ramp_uv, filtered_ramp, key_response, visible_normal, local_illumination, illuminate};

@if(WORLD_SURFACE)
fn shadow_coverage(uv: vec2<f32>, depth: f32) -> f32 {
    let shadow = textureSampleLevel(shadow_texture, shadow_sampler, uv, 0.0);
    let caster_depth = shadow.r + shadow.g / 255.0;
    return select(0.0, shadow.a, caster_depth > depth * shadow.a);
}

@if(WORLD_SURFACE)
fn ground_shadow(projected: vec3<f32>) -> f32 {
    let pixel = fwidth(projected.xy);
    if any(projected.xy <= vec2<f32>(0.0)) || any(projected.xy >= vec2<f32>(1.0)) {
        return 0.0;
    }

    let size = vec2<f32>(textureDimensions(shadow_texture));
    if view.enhanced_lighting != 0u {
        // A rotated square covers the edge in both axes without enlarging
        // the map. Compare reverse-Z per tap to avoid smearing caster depth
        // across steps. Limit the footprint to keep small shadows grounded.
        let spread = clamp(pixel * size, vec2<f32>(1.0), vec2<f32>(2.0)) / size;
        let a = spread * vec2<f32>(0.62, 0.24);
        let b = spread * vec2<f32>(-0.24, 0.62);
        return 0.25 * (
            shadow_coverage(projected.xy - a, projected.z) +
            shadow_coverage(projected.xy + a, projected.z) +
            shadow_coverage(projected.xy - b, projected.z) +
            shadow_coverage(projected.xy + b, projected.z));
    }

    // Classic magnification only blends across a boundary spanned by a pixel.
    let texel = projected.xy * size;
    let boundary = round(texel);
    let footprint = clamp(pixel * size, vec2<f32>(0.0001), vec2<f32>(1.0));
    let offset = clamp((texel - boundary) / footprint, vec2<f32>(-0.5), vec2<f32>(0.5));
    return shadow_coverage((boundary + offset) / size, projected.z);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    @if(NATIVE_IMMEDIATE_SLOT)
    let slot = native_immediate.slot;
    @else
    let slot = in.material_slot;
    let material = surface_data(slot);
    @if(WORLD_SURFACE)
    let field_lighting = false;
    @else
    let field_lighting = (material.flags & 8u) != 0u;
    let red_channel = (material.flags & 1u) != 0u;
    @if(WORLD_SURFACE)
    var tint = in.material_tint;
    @else
    var tint = material.tint;
    @if(VERTEX_ALPHA && VERTEX_COLORS)
    if (in.channels & 8u) != 0u { tint.a = 1.0; }
    // Keep field/battle arithmetic and the byte-filtered 1/128-texel grid intact.
    @if(WORLD_SURFACE && CLAMP_COLOR)
    let uv_offsets = material.uv_offsets + material.uv_motion * in.material_alpha;
    @if(!WORLD_SURFACE)
    let uv_offsets = material.uv_offsets;
    @if(!WORLD_SURFACE)
    let shades = material.shade_colors;
    @if(WORLD_SURFACE)
    let coverage = ground_shadow(in.world_position.xyz);
    var color = tint;
    @if(WORLD_SURFACE && CONSTANT_COLOR)
    color = vec4<f32>(tint.rgb * (1.0 - 0.5 * coverage), tint.a);
    @if(!CONSTANT_COLOR) {
        // Apply the channel swap to the unlit multiplier too; selector tint can be colored.
        tint = tev_input(tint, red_channel);
        var raster = vec4<f32>(1.0);
        @if(VERTEX_COLORS) {
            if (in.channels & 8u) != 0u {
                raster = in.color;
                @if(CLAMP_COLOR) {
                    let opacity = round(in.color.a * 255.);
                    raster.a = (opacity + floor(opacity / 128.)) / 256.;
                }
            }
        }
        @if(WORLD_SURFACE)
        raster = vec4<f32>(raster.rgb - min(raster.rgb, vec3<f32>(0.5)) * coverage, raster.a);
        @if(VERTEX_NORMALS && !WORLD_SURFACE)
        if !field_lighting && (in.channels & 1u) != 0u && material.scenery_lighting.ambient.w != 0.0 {
            raster = vec4<f32>(raster.rgb * in.world_normal, raster.a);
        }
        raster = tev_input(raster, red_channel);
        @if(!WORLD_SURFACE && VERTEX_COLORS)
        if !field_lighting && (material.flags & 64u) != 0u && (in.channels & 8u) != 0u {
            // Add ambient light before texturing. Opacity still multiplies.
            raster = vec4<f32>(saturate(raster.rgb + tint.rgb), raster.a);
            tint = vec4<f32>(1.0, 1.0, 1.0, tint.a);
        }
        color = raster;
        @if(MULTIPLY_ALPHA_ONLY)
        let raster_alpha = color.a;
        var texture_color = vec4<f32>(1.0);
        @if(VERTEX_UVS_A) {
            @if(!WORLD_SURFACE || CLAMP_COLOR)
            let primary_uv = surface_uv(in.uv, material.uv_scales.xy, uv_offsets.xy,
                                        (material.flags & 128u) != 0u, color_texture);
            @else
            let primary_uv = in.uv;
            let primary = tev_input(sample_primary(slot, primary_uv), red_channel);
            if (in.channels & 2u) != 0u {
                texture_color *= primary;
                color *= primary;
            }
        }
        @if(VERTEX_NORMALS && !WORLD_SURFACE)
        if !field_lighting && (in.channels & 1u) != 0u && material.scenery_lighting.ambient.w != 0.0 {
            // Scenery channel lighting doubles the first color stage before clamping.
            color = vec4<f32>(min(color.rgb * 2.0, vec3<f32>(1.0)), color.a);
        }
        @if(VERTEX_UVS_B) {
            // Gradients precede the channel branch so absent padded UVs cost
            // no texture fetch while present channels keep their mip selection.
            @if(!WORLD_SURFACE || CLAMP_COLOR)
            let secondary_uv = surface_uv(in.uv_b, material.uv_scales.zw, uv_offsets.zw,
                                          (material.flags & 256u) != 0u, multiply_texture);
            @else
            let secondary_uv = in.uv_b;
            let secondary_dx = dpdx(secondary_uv);
            let secondary_dy = dpdy(secondary_uv);
            if (in.channels & 4u) != 0u {
                let secondary = tev_input(sample_secondary(slot, secondary_uv, secondary_dx, secondary_dy), red_channel);
                // Read particle alpha from the second palette independently of the color palette alpha.
                @if(MULTIPLY_ALPHA_ONLY) {
                    texture_color = vec4<f32>(texture_color.rgb, secondary.a);
                    color = vec4<f32>(color.rgb, raster_alpha * secondary.a);
                } @else {
                    texture_color *= secondary;
                    color *= secondary;
                }
            }
        }
        @if(VERTEX_NORMALS && !WORLD_SURFACE)
        var radiance = vec3<f32>(0.0);
        @if(VERTEX_NORMALS && !WORLD_SURFACE) {
            let point = in.world_position.xyz;
            let enhanced = per_pixel_toon(material.flags, material.field_light.w) && (in.channels & 1u) != 0u;
            var uv = in.world_normal.xy;
            var normal = vec3<f32>(0.0);
            var diffuse = 0.0;
            if enhanced {
                normal = unit_vector(in.world_normal);
                diffuse = dot(normal, unit_vector(material.field_light.xyz - point));
                uv = ramp_uv(diffuse, material.field_light.w);
            }
            // Compute gradients before non-uniform material and channel tests.
            let toon_dx = dpdx(uv);
            let toon_dy = dpdy(uv);
            let dx = dpdx(point);
            let dy = dpdy(point);
            if field_lighting && (in.channels & 1u) != 0u {
                var weights: vec3<f32>;
                if enhanced {
                    weights = filtered_ramp(slot, uv, toon_dx, toon_dy);
                } else {
                    weights = sample_toon(slot, uv, toon_dx, toon_dy).rgb;
                }
                let decoded_light = weights.r * shades[0].rgb + weights.g * shades[1].rgb + weights.b;
                let light = tev_input(vec4<f32>(decoded_light, 1.0), red_channel).rgb;
                // Round to bytes between the ambient and palette color products;
                // continuous float multiplication makes the characters slightly brighter.
                var ambient = vec3<f32>(255.0);
                // Apply channel lighting before swapping raster color channels.
                @if(VERTEX_COLORS) {
                    if (in.channels & 8u) != 0u {
                        let ambient_scale = tev_input(vec4<f32>(material.ambient_scale.rgb, 1.0), red_channel).rgb;
                        ambient = round(raster.rgb * 255.0 * ambient_scale);
                    }
                }
                // Custom opaque actors disable the first TEV gain; the later toon
                // palette stage still has its independent fourfold gain.
                let base_divisor = select(256.0, 64.0, material.ambient_scale.w != 0.0);
                let base = min(floor(round(texture_color.rgb * 255.0)
                    * (ambient + floor(ambient / 128.0)) / base_divisor + 0.5), vec3<f32>(255.0));
                let lit = min(floor(round(light * 255.0)
                    * (base + floor(base / 128.0)) / 64.0 + 0.5), vec3<f32>(255.0));
                color = vec4<f32>(lit / 255.0, color.a);
                if enhanced {
                    color = vec4<f32>(color.rgb * key_response(point, normal, diffuse), color.a);
                }
            }
            let receiver = !field_lighting && !red_channel && (material.flags & 512u) != 0u;
            if environment.light_count > 0u && (enhanced || receiver) {
                if receiver { normal = visible_normal(point, dx, dy); }
                radiance = local_illumination(point, normal, enhanced);
            }
        }
        // Model tints are rounded at the vertices before interpolation.
        @if(VERTEX_ALPHA)
        if !field_lighting { color = vec4<f32>(color.rgb * 4., color.a); }
        @if(!(VERTEX_ALPHA) && !WORLD_SURFACE)
        if !field_lighting && material.ambient_color.w != 0.0 {
            color = vec4<f32>(min(color.rgb * material.ambient_color.rgb / 64.0,
                vec3<f32>(1.0)), color.a);
        }
        color *= tint;
        // A spell illuminates the tinted room independently of the stage's
        // ambient color. Apply it before fog without changing alpha coverage.
        @if(VERTEX_NORMALS && !WORLD_SURFACE)
        if any(radiance > vec3<f32>(0.0)) {
            color = vec4<f32>(illuminate(color.rgb, radiance), color.a);
        }
        @if(VERTEX_UVS_A && !WORLD_SURFACE)
        if view.enhanced_lighting != 0u && material.contact_shadow_uv.x > 0.0 {
            let q = 2.0 * in.uv / material.contact_shadow_uv - 1.0;
            color.a *= 1.0 - smoothstep(0.08, 1.0, dot(q, q));
        }
    }

    // Filtered particle alpha is rounded before testing coverage.
    @if(CLAMP_COLOR)
    color.a = floor(color.a * 255. + 0.5) / 255.;
    @if(!WORLD_SURFACE)
    if (material.flags & 2u) != 0u && in.world_position.w < 0. { discard; }
    if color.a < material.alpha_cutoff { discard; }
    // One-byte opacity covers geometry but contributes no blended color.
    @if(CLAMP_COLOR) {
        if color.a == 1. / 255. { color.a = 0.; }
        color = vec4<f32>(dithered_bytes(color.rgb, in.position.xy) / 255., color.a);
    }
    @if(WORLD_SURFACE)
    if view.shadow_pass != 0u {
        // Split reverse-Z across two bytes to resolve shallow ground contact.
        // Weight it by coverage so blending and filtering preserve silhouette edges.
        let depth = in.position.z * 255.0;
        return vec4<f32>(floor(depth) / 255.0, fract(depth), 0.0, 1.0) * color.a;
    }
    var fog_range = material.fog_range.xyz;
    var fog_color = material.fog_color.rgb;
    // The camera owns common ranges; individual background/cut draws can
    // retain a material range. Field fog uses GX's exponential curve.
    @if(DISTANCE_FOG)
    if material.fog_range.w != 0.0 {
        fog_range = vec3<f32>(environment.be.xy, select(0.0, 2.0, material.fog_range.w < 1.5));
        fog_color = environment.base_color.rgb;
    }
    if fog_range.y != fog_range.x {
        // View depth avoids backend differences in fragment W and also works
        // with orthographic projections.
        @if(WORLD_SURFACE)
        let depth = in.world_position.w;
        @else
        let depth = -position_world_to_view(in.world_position.xyz).z;
        var fog = clamp((depth - fog_range.x)
            / (fog_range.y - fog_range.x), 0.0, 1.0);
        @if(!WORLD_SURFACE)
        if fog_range.z > 0.0 {
            // GX exponential curves operate on the clamped depth fraction.
            fog = 1.0 - exp2(-8.0 * pow(fog, fog_range.z));
        }
        @if(CLAMP_COLOR)
        fog = round(fog * 256.) / 256.;
        color = vec4<f32>(mix(color.rgb, fog_color, fog), color.a);
    }
    // Store six-bit channels only after fog has been mixed into the color.
    @if(CLAMP_COLOR)
    color = vec4<f32>(floor(clamp(color.rgb, vec3<f32>(0.), vec3<f32>(1.)) * (255. / 4.)) / 63., color.a);
    return color;
}
