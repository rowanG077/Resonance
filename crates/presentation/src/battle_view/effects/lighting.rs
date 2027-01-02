//! Collect light from the actual draw geometry, after resolving interpolation,
//! billboards, joint attachments and group copies. No independent effect clock.
use crate::{lighting::Lights, materials::GeometryVertex};
use bevy::prelude::*;
use resonance_battle::{
    Activity, ActorFrame, BattleFrame, EffectModelFrame, Element, ParticleFrame, Side,
};
use resonance_content::battle_effect::{
    EffectOperation, SourceBank, document, visual::ParticleVisual,
};
use std::collections::BTreeSet;
use symphonia_constants::CommonEffect;

/// Landing dust, status notices and ordinary hit flashes also use additive
/// blending. Resolve their templates once from the common bank's schedules.
pub(super) fn unlit(bank: &SourceBank) -> BTreeSet<u16> {
    if bank.document.as_deref() != Some(document::COMMON) {
        return BTreeSet::new();
    }
    use CommonEffect::*;
    [
        TakeoffLanding,
        Breakfall,
        Acquisition,
        ResultAdvancement,
        Defeat,
        Guard,
        RepeatedGuard,
        GuardBreak,
        Impact,
        CompactImpact,
    ]
    .into_iter()
    .filter_map(|effect| bank.programs.get(usize::from(effect.raw())))
    .flatten()
    .filter_map(|event| match event.operation {
        EffectOperation::Spawn { particle, .. } => Some(u16::from(particle)),
        _ => None,
    })
    .collect()
}

pub(super) fn casting(lights: &mut Lights, frame: &BattleFrame) {
    // Chanting precedes the first visible spell particle. Grow a pool
    // of light at the caster's feet, following their sampled root.
    for body in &frame.models {
        let Some(actor) = frame.actors.get(body.actor.index()) else {
            continue;
        };
        if !matches!(actor.activity, Activity::Casting { .. })
            || !body.visible
            || !super::super::actor_visible(frame, body.actor)
        {
            continue;
        }
        let charge = frame
            .actions
            .iter()
            .find(|(_, id, _)| *id == body.actor)
            .map_or(1., |&(_, _, age)| (age as f32 / 12.).min(1.));
        let point = Vec3::from_slice(&body.world[3]) + Vec3::Y * 55.;
        let alpha = f32::from(body.tint[3]) / 255.;
        lights.push(point, 310., tint(actor), 0.70 * alpha * charge);
    }
}

// Neutral sprites often get their color from the texture. Use the current
// element when available, without giving party spells a weapon's affinity.
fn tint(actor: &ActorFrame) -> Vec3 {
    let element = actor.cast_element.or_else(|| match actor.side {
        Side::Enemy => actor.inherited_element(),
        Side::Party => actor.elements.action,
    });
    match element {
        Some(Element::Fire) => Vec3::new(1., 0.25, 0.06),
        Some(Element::Water) => Vec3::new(0.08, 0.43, 1.),
        Some(Element::Wind) => Vec3::new(0.21, 1., 0.53),
        Some(Element::Earth) => Vec3::new(1., 0.57, 0.15),
        Some(Element::Lightning) => Vec3::new(0.57, 0.28, 1.),
        Some(Element::Ice) => Vec3::new(0.26, 0.9, 1.),
        Some(Element::Light) => Vec3::new(1., 0.88, 0.48),
        Some(Element::Darkness) => Vec3::new(0.78, 0.1, 1.),
        None if actor.cast_target.is_some() => Vec3::new(0.25, 1., 0.65),
        None if matches!(actor.activity, Activity::Casting { .. }) || actor.cast_releasing => {
            Vec3::new(0.27, 0.62, 1.)
        }
        None => Vec3::ONE,
    }
}

fn emit(
    lights: &mut Lights,
    frame: &BattleFrame,
    p: &ParticleFrame,
    point: Vec3,
    radius: f32,
    rgb: Vec3,
    intensity: f32,
) {
    let peak = rgb.max_element();
    if peak <= 0. || intensity <= 0. {
        return;
    }
    let mut hue = rgb / peak;
    if let Some(owner) = frame.actors.get(p.owner.index()) {
        // Preserve the artist's tint on already colorful particles.
        let neutral = ((hue.min_element() - 0.65) / 0.35).clamp(0., 1.);
        hue = hue.lerp(tint(owner), neutral);
    }
    // Cast beyond the footprint of the additive artwork. The flash itself
    // often obscures the entire center of a short-range light.
    lights.push(point, radius * 1.45, hue, 1.8 * intensity * peak.min(1.));
}

pub(super) fn model(
    lights: &mut Lights,
    frame: &BattleFrame,
    p: &ParticleFrame,
    model: &EffectModelFrame,
) {
    let [r, g, b, a] = p.state.colors[0].map(|v| f32::from(v as u8));
    // Model colors use 64 for unit gain, unlike textured sprite colors.
    // Include joint scale as well as the model's own expansion or collapse.
    let scale = model.world[..3]
        .iter()
        .map(|column| Vec3::from_slice(column).length_squared())
        .fold(0., f32::max)
        .sqrt();
    let mut point = Vec3::from_slice(&model.world[3]);
    point.y = point.y.max(55.);
    emit(
        lights,
        frame,
        p,
        point,
        (100. + 110. * scale).min(350.),
        Vec3::new(r, g, b) / 64.,
        0.65 * scale.min(1.) * a / 255.,
    );
}

pub(super) fn sprite(
    lights: &mut Lights,
    frame: &BattleFrame,
    p: &ParticleFrame,
    visual: &ParticleVisual,
    vertices: &[GeometryVertex],
) {
    let mut area = 0.;
    let mut weight = 0.;
    let mut center = Vec3::ZERO;
    let mut rgb = Vec3::ZERO;
    let mut low = f32::INFINITY;
    for tri in vertices.as_chunks::<3>().0 {
        let points = tri.map(|v| Vec3::from_slice(&v.position));
        if p.state.effect_group.is_some() && points.iter().all(|v| v.y < 0.) {
            continue;
        }
        let [a, b, c] = points;
        let size = (b - a).cross(c - a).length() * 0.5;
        area += size;
        for (point, v) in points.into_iter().zip(tri) {
            low = low.min(point.y);
            let w = size * v.color[3] / 3.;
            weight += w;
            center += point * w;
            rgb += Vec3::from_slice(&v.color) * w;
        }
    }
    // A humanoid is about 160 units tall. Fade in above the scale of
    // individual sparks, dust motes and thin hit streaks.
    let span = area.sqrt();
    if span <= 36. || weight <= 0. {
        return;
    }
    center /= weight;
    // The impact end of a ground-relative lightning bolt illuminates the
    // floor even when the bolt extends hundreds of units above the fight.
    if visual.ground_relative {
        center.y = center.y.min(low + 85.);
    }
    center.y = center.y.max(55.);
    let radius = (100. + 1.1 * span).min(420.);
    let intensity = ((span - 36.) / 90.).min(1.) * (weight / area).sqrt();
    emit(
        lights,
        frame,
        p,
        center,
        radius,
        2. * rgb / weight,
        intensity,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle_view::fixtures::{masked_particle, particles, visual};
    use crate::weapon_geometry::Vertices;

    #[test]
    fn grouped_sprite_light_follows_visible_joints_and_retires_on_fade() -> anyhow::Result<()> {
        let frame = BattleFrame::default();
        let mut declaration = masked_particle();
        let visual = visual(&mut declaration);
        let mut particle = particles(1)?.remove(0);
        particle.state.effect_group = Some(0);
        let mut vertices = Vertices::default();
        let visible = Vec3::new(500., 120., 0.);
        // The faded and below-floor copies must not pull the light away
        // from the only joint still drawing a bright sprite.
        for (center, alpha) in [
            (visible, 1.),
            (Vec3::new(-500., 120., 0.), 0.),
            (Vec3::new(0., -300., 0.), 1.),
        ] {
            let x = Vec3::X * 64.;
            let y = Vec3::Y * 64.;
            vertices.quad(
                [
                    center - x - y,
                    center + x - y,
                    center - x + y,
                    center + x + y,
                ],
                [[0.; 2]; 4],
                [[1., 0.5, 0., alpha]; 4],
            );
        }
        let mut lights = Lights::default();
        sprite(&mut lights, &frame, &particle, visual, &vertices);
        assert_eq!(lights.len(), 1);
        // A second source at that joint must merge with the existing light.
        lights.push(visible, 160., Vec3::ONE, 1.);
        assert_eq!(lights.len(), 1);
        for v in vertices.iter_mut() {
            v.color[3] = 0.;
        }
        let mut faded = Lights::default();
        sprite(&mut faded, &frame, &particle, visual, &vertices);
        assert_eq!(faded.len(), 0);
        Ok(())
    }
}
