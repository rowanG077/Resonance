//! Stored skill artwork joins the ordinary effect and model resource preparation.
use anyhow::{Context, Result};
use resonance_content::battle_scene;
use symphonia_constants::BattleSkillId;

pub(crate) fn contains(catalogue: u16) -> bool {
    BattleSkillId::try_from(catalogue).is_ok()
}

/// Falcon's Crest keeps its artwork on the same elapsed schedule as its prepared attack.
pub(crate) fn falcon(
    resources: &mut super::encounter::resources::Resources<'_>,
    attack: &mut resonance_battle::PreparedAttack,
    model: &resonance_battle::ModelDefinition,
) -> Result<()> {
    use resonance_battle::{AttackEvent, AttackOrigin, EffectAppearance, SpellCamera, StageTint};
    const CATALOGUE: u16 = BattleSkillId::FalconsCrest.raw();
    const SWORD_APPEARS: u16 = 25;
    const SWORD_RESTORES: u16 = 304;
    const EFFECT_HOLD_START: u16 = 141;
    const EFFECT_HOLD_DURATION: u16 = 32;
    const PORTRAIT_START: u16 = 142;
    const PORTRAIT_DURATION: u16 = 64;

    let mut bank = resources
        .skill_scenes
        .get(&CATALOGUE)
        .context("Falcon's Crest has no prepared scene")?
        .bank
        .clone();
    bank.members = vec![1, 2];
    resources.prepared.effect(bank.clone())?;
    let weapons = resources
        .skill_weapons
        .get(&(resources.party_owner()?.clone(), CATALOGUE))
        .context("Falcon's Crest has no prepared sword")?
        .clone();
    let effect = |member| EffectAppearance {
        resource: bank.resource,
        member,
    };
    attack.events.extend([
        (
            0,
            AttackEvent::StageTint(StageTint {
                color: [0; 3],
                duration: 316,
            }),
        ),
        (
            0,
            AttackEvent::SceneCamera(SpellCamera {
                bounds: battle_scene::CameraBounds {
                    minimum_distance: 2050.,
                    minimum_elevation: 20.5,
                },
                duration: 301,
            }),
        ),
        (
            0,
            AttackEvent::InitializedActionEffect {
                appearance: effect(1),
                origin: AttackOrigin::ActorRoot,
            },
        ),
        (SWORD_APPEARS, AttackEvent::TemporaryWeapons(weapons)),
        (
            EFFECT_HOLD_START,
            AttackEvent::HoldEffects(EFFECT_HOLD_DURATION),
        ),
        (
            SWORD_APPEARS,
            AttackEvent::WeaponVisibility(vec![(Some(resonance_battle::WeaponSlot(1)), false)]),
        ),
        (
            PORTRAIT_START,
            AttackEvent::Cutin {
                catalogue: resonance_battle::TechniqueId(CATALOGUE),
                duration: PORTRAIT_DURATION,
            },
        ),
        (SWORD_RESTORES, AttackEvent::RestoreWeapons),
    ]);
    for (at, name) in [
        (SWORD_APPEARS, "kk00"),
        (SWORD_RESTORES, "kk00"),
        (SWORD_RESTORES, "kk01"),
    ] {
        let bone = model
            .skeleton
            .bones
            .iter()
            .position(|bone| bone.name == name)
            .with_context(|| format!("Falcon's Crest is missing sword attachment {name}"))?;
        attack.events.push((
            at,
            AttackEvent::EffectAt {
                appearance: effect(2),
                origin: AttackOrigin::Bone(resonance_battle::MeleeAnchor {
                    group: None,
                    resource: model.resource,
                    bone: u16::try_from(bone)?,
                }),
                heading: None,
                scale: Some(1.),
                follow: false,
            },
        ));
    }
    attack.events.sort_by_key(|(at, _)| *at);
    Ok(())
}
