// Character lighting in the same color space as the authored toon palette.
import resonance_presentation::native_frame::{view, environment, position_world_to_view};
@if(!WORLD_SURFACE)
import resonance_presentation::surface_bindings::sample_toon;

fn unit_vector(v: vec3<f32>) -> vec3<f32> {
    return v * inverseSqrt(max(dot(v, v), 1e-16));
}

fn per_pixel_toon(flags: u32, strength: f32) -> bool {
    // Toon ramp (8) on a receiving material (512), without the red-channel
    // hourglass override (1). Leave palette-only particle effects alone.
    @if(VERTEX_ALPHA)
    return false;
    @else
    return view.enhanced_lighting != 0u && (flags & (512u | 9u)) == (512u | 8u) && strength > 0.0;
}

// Evaluate the signed diffuse + ambient expression continuously. Keep the
// original ramp and shade endpoints, including custom textures and colors.
fn ramp_uv(diffuse: f32, strength: f32) -> vec2<f32> {
    let s = strength / 255.0;
    return vec2<f32>(s * saturate(s * (1.0 + diffuse)), 16.0 / 255.0);
}

@if(!WORLD_SURFACE)
fn filtered_ramp(slot: u32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec3<f32> {
    let center = sample_toon(slot, uv, dx, dy).rgb;
    // Integrate over a pixel instead of adding a fixed-width gradient to
    // every band. A narrow footprint is already filtered by the sampler.
    let width = min(abs(dx.x) + abs(dy.x), 0.16);
    if width <= 1.0 / 256.0 { return center; }
    let step = vec2<f32>(width / 3.0, 0.0);
    let low = sample_toon(slot, saturate(uv - step), dx, dy).rgb;
    let high = sample_toon(slot, saturate(uv + step), dx, dy).rgb;
    return (low + center + high) / 3.0;
}

fn to_view(normal: vec3<f32>) -> vec3<f32> {
    return (view.view_from_world * vec4<f32>(normal, 0.0)).xyz;
}

fn key_response(point: vec3<f32>, normal: vec3<f32>, diffuse: f32) -> vec3<f32> {
    // Slightly cooler fill and a narrow highlight along the lit silhouette.
    // Multiplication preserves ink, dark costume details and scripted black.
    let facing = abs(dot(to_view(normal), unit_vector(-position_world_to_view(point))));
    let edge = 1.0 - smoothstep(0.0, 0.46, facing);
    let key = smoothstep(-0.65, 0.9, diffuse);
    let fill = mix(vec3<f32>(0.84, 0.90, 1.055), vec3<f32>(1.12, 1.08, 1.025), key);
    return fill + vec3<f32>(0.33, 0.30, 0.23) * edge * key;
}

// Most environment meshes have a single placeholder normal, even on walls.
// Face the geometric normal toward the eye for mirrored and two-sided draws.
fn visible_normal(point: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec3<f32> {
    let n = unit_vector(cross(dx, dy));
    return select(n, -n, dot(to_view(n), position_world_to_view(point)) > 0.0);
}

fn local_illumination(point: vec3<f32>, normal: vec3<f32>, character: bool) -> vec3<f32> {
    var radiance = vec3<f32>(0.0);
    if dot(normal, normal) < 0.5 { return radiance; }
    // At a grazing view angle, let the side facing a spell catch a bright
    // rim even on very dark hair and clothing.
    var rim = 0.0;
    if character {
        let facing = abs(dot(to_view(normal), unit_vector(-position_world_to_view(point))));
        rim = 1.0 - smoothstep(0.0, 0.55, facing);
    }
    for (var i = 0u; i < environment.light_count; i++) {
        let light = environment.lights[i];
        let delta = light.position_radius.xyz - point;
        let radius = light.position_radius.w;
        let d2 = dot(delta, delta);
        let radius2 = radius * radius;
        if d2 < radius2 {
            // The visible flame or spell has a finite extent. Near it,
            // light can wrap over a lip even when the center is recessed.
            let extent = min(radius * 0.2, 90.0);
            let diffuse = saturate((dot(normal, delta) + extent) / (sqrt(d2) + extent));
            let falloff = 1.0 - d2 / radius2;
            let fade = falloff * falloff;
            radiance += light.radiance.rgb * (diffuse * fade * (1.0 + rim));
        }
    }
    return radiance;
}

fn illuminate(rgb: vec3<f32>, radiance: vec3<f32>) -> vec3<f32> {
    // The texture already contains the room's painted shadows. Give the
    // local light its own exposure, keeping ink and scripted black intact.
    let base = saturate(rgb);
    let coverage = smoothstep(0.0, 0.12, max(base.r, max(base.g, base.b)));
    let response = coverage * (0.44 + 0.56 * sqrt(base));
    // Compress all channels together so strong colored lights keep their hue.
    let peak = max(radiance.r, max(radiance.g, radiance.b));
    return rgb + (radiance / (0.65 + peak)) * response * (1.0 - base);
}
