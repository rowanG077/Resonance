//! Bind common contact programs and element tints before activation.
use resonance_battle::EffectAppearance;
use resonance_content::battle_effect::Tints;
use std::collections::BTreeSet;
use symphonia_constants::CommonEffect;

#[derive(Debug, Clone, Copy)]
pub struct ContactElementFeedback {
    /// None means an intentionally empty element entry.
    pub effect: Option<EffectAppearance>,
    pub color: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct ContactArt {
    pub ordinary: EffectAppearance,
    pub compact_impact: EffectAppearance,
    pub guard: EffectAppearance,
    pub repeated_guard: EffectAppearance,
    pub critical: EffectAppearance,
    pub guard_break: EffectAppearance,
    pub overlimit: EffectAppearance,
    /// Neutral first, followed by Element::ALL.
    pub elements: [ContactElementFeedback; 9],
}

pub fn admission(
    source: Option<&Tints>,
    flash: Option<resonance_content::arte::AdmissionFlash>,
) -> Option<[u8; 3]> {
    use resonance_content::arte::AdmissionFlash;
    let colors = &source?.admission_colors;
    let [r, g, b, _] = match flash? {
        AdmissionFlash::Basic => colors.basic,
        AdmissionFlash::Advanced => colors.advanced,
        AdmissionFlash::Arcane => colors.arcane,
    };
    Some([r, g, b])
}

pub fn prepare(
    source: &Tints,
    common_resource: resonance_battle::ResourceId,
) -> (ContactArt, Vec<u16>) {
    let appearance = |member| EffectAppearance {
        resource: common_resource,
        member,
    };
    let mut members = BTreeSet::new();
    // Prepare all elements because equipment can change them during battle.
    let elements = std::array::from_fn(|index| {
        let member = u16::from(source.contact_effects[index]);
        if member != 0 {
            members.insert(member);
        }
        ContactElementFeedback {
            effect: (member != 0).then(|| appearance(member)),
            color: source.contact_colors[index][..3].try_into().unwrap(),
        }
    });
    let mut contact = |effect: CommonEffect| {
        members.insert(effect.raw());
        appearance(effect.raw())
    };
    (
        ContactArt {
            ordinary: contact(CommonEffect::Impact),
            compact_impact: contact(CommonEffect::CompactImpact),
            guard: contact(CommonEffect::Guard),
            repeated_guard: contact(CommonEffect::RepeatedGuard),
            critical: contact(CommonEffect::Critical),
            guard_break: contact(CommonEffect::GuardBreak),
            overlimit: contact(CommonEffect::OverLimitContact),
            elements,
        },
        members.into_iter().collect(),
    )
}
