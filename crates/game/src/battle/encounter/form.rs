//! A form borrows a profile and supplies its own performance for each Unison scene.
use crate::battle::{martial::Guard, unison::FormTracks};
use crate::prelude::*;
use resonance_battle::{ArteScene, AttackEvent, PreparedAttack};
use resonance_content::{
    battle_rules::Captured,
    characters,
    menu_data::{BattleForm, FormCutin},
    sound,
};

/// Each playable branch gets its own guard startup and checks its own cut-in deadline.
pub(super) fn apply_attack(
    attack: &mut PreparedAttack,
    guard: Option<&Guard>,
    cutin: Option<(ArteScene, &FormCutin)>,
) -> Result<()> {
    if let Some(entry) = &mut attack.entry {
        apply_attack(Arc::make_mut(&mut entry.alternate), guard, cutin)?;
    }

    if let Some(guard) = guard {
        guard.apply(attack);
    }
    let Some((scene, portrait)) = cutin else {
        return Ok(());
    };
    // A successful steal replaces the rest of the track on the attempt tick.
    // Drop the original portrait even if the form portrait already ran.
    for (attempt, event) in &mut attack.events {
        if let AttackEvent::Steal(recipe) = event {
            let success = Arc::make_mut(&mut Arc::make_mut(recipe).success);
            replace_cutin(success, *attempt, scene, portrait)?;
        }
    }
    replace_cutin(attack, 0, scene, portrait)
}

fn replace_cutin(
    attack: &mut PreparedAttack,
    start: u16,
    scene: ArteScene,
    portrait: &FormCutin,
) -> Result<()> {
    attack
        .events
        .retain(|(_, event)| !matches!(event, AttackEvent::Cutin { .. }));
    let at = portrait.at;
    if at < start {
        return Ok(());
    }
    (portrait.duration > 0 && at < attack.end_at).require_with(|| {
        format!(
            "invalid cut-in timing at tick {at} for track ending at {}",
            attack.end_at
        )
    })?;
    let index = attack.events.partition_point(|(tick, _)| *tick <= at);
    attack.events.insert(
        index,
        (
            at,
            AttackEvent::Cutin {
                scene,
                image: 0,
                duration: portrait.duration,
                hold_ticks: 0,
            },
        ),
    );
    Ok(())
}

pub(super) fn apply(
    snapshot: &mut Snapshot,
    rules: &mut Captured,
    owner: &characters::Key,
    form: &BattleForm,
) -> Result<FormTracks> {
    snapshot.resource(&form.profile)?;
    let profile = snapshot.catalogue()?.shared(&form.profile)?;
    Arc::make_mut(&mut rules.party)
        .members
        .insert(owner.clone(), profile);

    let sounds = snapshot.library().catalogue::<sound::Definition>()?;
    let mut tracks = FormTracks::new();
    for (scene, track) in &form.unison {
        (track.role < 2 && rules.unison.combinations.iter().any(|c| &c.scene == scene))
            .require_with(|| {
                format!(
                    "invalid battle form Unison scene {scene} or role {}",
                    track.role
                )
            })?;
        let track = track.clone().try_map(|event| {
            event.try_map(
                Ok,
                Ok,
                Ok,
                |key| sounds.bind_sound(&key, sound::Role::ActionVoice),
                Ok,
                Ok,
                Ok,
            )
        })?;
        tracks.insert(scene.clone(), track);
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    use resonance_battle::{AttackEntry, EntryCondition, StealDefinition};

    fn with_cutin(end: u16) -> PreparedAttack {
        PreparedAttack {
            events: vec![(
                4,
                AttackEvent::Cutin {
                    scene: ArteScene::Skill(7),
                    image: 0,
                    duration: 44,
                    hold_ticks: 30,
                },
            )],
            ..PreparedAttack::new(end)
        }
    }

    fn portrait(at: u16) -> FormCutin {
        FormCutin {
            at,
            duration: 10,
            portrait: resonance_content::font::UiTexture {
                path: "portrait.ktx2".into(),
                width: 10,
                height: 10,
            },
        }
    }

    const SCENE: ArteScene = ArteScene::Form { arte: 7, owner: 1 };

    #[test]
    fn hammer_branches_receive_guard_and_check_their_own_cut_in_time() -> Result<()> {
        let mut attack = with_cutin(10);
        attack.entry = Some(AttackEntry {
            alternate: with_cutin(5).into(),
            condition: EntryCondition::Lucky {
                minimum_uses: 20,
                luck_divisor: 8u16.try_into()?,
            },
        });
        assert!(apply_attack(&mut attack.clone(), None, Some((SCENE, &portrait(5)))).is_err());
        let guard = Guard::Profile(vec![AttackEvent::SpecialGuard, AttackEvent::sound(None)]);
        apply_attack(&mut attack, Some(&guard), Some((SCENE, &portrait(4))))?;
        let entry = attack.entry.as_ref().unwrap();
        assert!(matches!(entry.condition, EntryCondition::Lucky { .. }));
        for track in [&attack, entry.alternate.as_ref()] {
            assert!(matches!(
                track.events.as_slice(),
                [
                    (0, AttackEvent::SpecialGuard),
                    (0, AttackEvent::Sound { .. }),
                    (
                        4,
                        AttackEvent::Cutin {
                            scene: SCENE,
                            hold_ticks: 0,
                            ..
                        }
                    ),
                ]
            ));
        }
        Ok(())
    }

    #[test]
    fn successful_steal_keeps_only_portraits_due_from_the_attempt_onward() -> Result<()> {
        for at in [1, 2, 3] {
            let mut attack = PreparedAttack::new(10);
            attack.events.push((
                2,
                AttackEvent::Steal(Arc::new(StealDefinition {
                    luck_divisor: 10u16.try_into()?,
                    success: with_cutin(8).into(),
                    success_voice: None,
                    failure_voice: None,
                    gald: false,
                })),
            ));
            apply_attack(
                &mut attack,
                Some(&Guard::Plain),
                Some((SCENE, &portrait(at))),
            )?;
            let success = attack
                .events
                .iter()
                .find_map(|(_, event)| match event {
                    AttackEvent::Steal(recipe) => Some(recipe.success.as_ref()),
                    _ => None,
                })
                .context("missing steal attempt")?;
            assert_eq!(success.events.len(), usize::from(at >= 2));
            if at >= 2 {
                assert!(
                    matches!(success.events[0], (tick, AttackEvent::Cutin { scene: SCENE, .. }) if tick == at)
                );
            }
        }
        Ok(())
    }
}
