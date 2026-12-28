//! Apply a form only to this encounter's private party and rule tables.
use crate::battle::{
    martial::Guard,
    unison::{FormTrack, FormTracks},
};
use anyhow::{Context, Result, ensure};
use resonance_battle::{ActionExecution, ArteScene, AttackEvent, PreparedAttack};
use resonance_content::{
    arte::Catalogue,
    battle_normal::document::Role,
    battle_rules::Captured,
    characters,
    library::Snapshot,
    menu_data::{BattleForm, FormCutin},
    sound,
};
use resonance_events::party::Member;
use std::sync::Arc;

/// Entry choices must remain the only event on their track. Each playable
/// branch gets its own guard startup and checks its own cut-in deadline.
pub(super) fn apply_attack(
    attack: &mut PreparedAttack,
    guard: Option<&Guard>,
    cutin: Option<(ArteScene, &FormCutin)>,
) -> Result<()> {
    fn track(
        definition: &mut Arc<resonance_battle::ActionDefinition>,
    ) -> Result<&mut PreparedAttack> {
        match &mut Arc::make_mut(definition).execution {
            ActionExecution::Attack(attack) => Ok(attack),
            _ => anyhow::bail!("attack choice requires attacks"),
        }
    }

    if let [
        (0, AttackEvent::ChooseAirborne(variants) | AttackEvent::ChooseHammer { variants, .. }),
    ] = attack.events.as_mut_slice()
    {
        for variant in variants {
            apply_attack(track(variant)?, guard, cutin)?;
        }
        return Ok(());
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
            let success = track(&mut Arc::make_mut(recipe).success)?;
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
    ensure!(
        portrait.duration > 0 && at < attack.end_at,
        "invalid cut-in timing at tick {at} for track ending at {}",
        attack.end_at
    );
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
    rules: &mut Captured<Catalogue>,
    owner: &characters::Key,
    member: &mut Member,
    form: &BattleForm,
) -> Result<FormTracks> {
    let mut profile = snapshot.capture_resource(&form.profile)?;
    // A doll can borrow a profile without taking all of its hidden commands.
    profile
        .finishers
        .retain(|rule| form.hidden.contains(&rule.output));
    rules
        .techniques
        .set_repertoire(owner.clone(), &form.artes)?;
    if let Some(settings) = rules.unison.members.get_mut(owner) {
        settings.opener = profile
            .normal_attacks
            .get(&Role::Neutral)
            .context("missing neutral attack")?
            .action
            .clone();
        settings.voice = None;
    }
    rules.party.members.insert(owner.clone(), profile);
    member.techniques = form
        .artes
        .iter()
        .filter(|id| member.active_arte(id))
        .cloned()
        .collect();
    let progress = member
        .doll_progress
        .as_ref()
        .context("missing battle form progress")?;
    member.technique_uses.clone_from(&progress.uses);
    member.unison_arte.clone_from(&progress.unison_arte);

    let sounds = snapshot.library().catalogue::<sound::Definition>()?;
    let mut tracks = FormTracks::new();
    for (scene, track) in &form.unison {
        ensure!(
            track.role < 2 && rules.unison.combinations.iter().any(|c| &c.scene == scene),
            "invalid battle form Unison scene {scene} or role {}",
            track.role
        );
        let mut events = Vec::new();
        for (tick, event) in &track.events {
            let event = event.clone().try_map(
                Ok,
                Ok,
                Ok,
                |key| sounds.bind_sound(&key, sound::Role::ActionVoice),
                Ok,
                Ok,
                Ok,
            )?;
            events.push((*tick, event));
        }
        tracks.insert(
            scene.clone(),
            FormTrack {
                role: track.role,
                phase: track.phase,
                release_bone: track.release_bone.clone(),
                events,
            },
        );
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::{ActionDefinition, StealDefinition};

    fn track(end: u16) -> Arc<ActionDefinition> {
        Arc::new(ActionDefinition {
            normal: None,
            execution: ActionExecution::Attack(PreparedAttack {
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
            }),
            tp_cost: 0,
        })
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
        let mut attack = PreparedAttack::new(10);
        attack.events.push((
            0,
            AttackEvent::ChooseHammer {
                variants: [track(10), track(5)],
                minimum_uses: 20,
                toss_luck_divisor: 8,
            },
        ));
        assert!(apply_attack(&mut attack.clone(), None, Some((SCENE, &portrait(5)))).is_err());
        let guard = Guard::Profile {
            idle: None,
            events: vec![AttackEvent::SpecialGuard, AttackEvent::sound(None)],
        };
        apply_attack(&mut attack, Some(&guard), Some((SCENE, &portrait(4))))?;
        let [(0, AttackEvent::ChooseHammer { variants, .. })] = attack.events.as_slice() else {
            panic!("the entry must remain a single choice")
        };
        for variant in variants {
            let ActionExecution::Attack(track) = &variant.execution else {
                unreachable!()
            };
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
                    success: track(8),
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
            let success = attack.events.iter().find_map(|(_, event)| match event {
                AttackEvent::Steal(recipe) => Some(&recipe.success.execution),
                _ => None,
            });
            let Some(ActionExecution::Attack(success)) = success else {
                unreachable!()
            };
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
