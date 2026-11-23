//! Persistent enemy behavior independent of the selected attack.
#[cfg(test)]
use crate::ResourceId;
use crate::{
    Activity, Actor, ActorId, Battle, Cue, EnemyChoiceId, ModelRequest as Model, PreparedBattle,
    WeaponSlot, enemy_transformation::State as Stage, state::ActorTask,
};
use EnemyBehavior::*;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    animation::Matrix,
    battle_action::{EnemyStation, WeaponDrop},
};
use std::{ops::Range, sync::Arc};

#[derive(Debug, Clone)]
pub enum EnemyBehavior {
    HealthRecoil {
        hp_percent: u8,
        knockdown_immune: bool,
        clear_pending_on_hit: bool,
    },
    /// Leave when either the health threshold or elapsed gameplay time is reached.
    Retreat {
        hp_percent: u8,
        after_ticks: u32,
    },
    /// Permanently change choices and clear selected restrictions.
    HealthStage {
        hp_percent: u8,
        motion_aliases: Vec<(u16, Option<u16>)>,
        release: resonance_content::battle_action::StageRelease,
        initial_station: EnemyStation,
        initial_actions: Range<EnemyChoiceId>,
        final_actions: Range<EnemyChoiceId>,
    },
    CarriedAnimationRate {
        slot: WeaponSlot,
        rate: f32,
    },
    ReplaceWeapon {
        action: EnemyChoiceId,
        hide_at: u32,
        replace_at: u32,
        source: WeaponSlot,
        destination: WeaponSlot,
        disabled_action: EnemyChoiceId,
    },
    /// Show the selected attack's weapons and hide them on leaving the attack.
    ActionWeapons {
        groups: Vec<Vec<Arc<crate::WeaponDefinition>>>,
        actions: Vec<Option<u8>>,
        idle_group: Option<u8>,
        effect: crate::EffectAppearance,
        anchors: Vec<crate::MeleeAnchor>,
        drop_on_hurt: Option<(WeaponDrop, crate::MeleeAnchor)>,
    },
    ThreeStations {
        action: EnemyChoiceId,
        rearm_ticks: u64,
        stations: [EnemyStation; 3],
        change_at: u32,
    },
    ModelParts {
        bone_scales: Vec<(u16, [f32; 3])>,
    },
    Transformation {
        reveal_hp_percent: u8,
        revealed_bones: Vec<u16>,
        reveal_armor: Option<u8>,
        airborne_hp_percent: u8,
        airborne_recover_in_air: bool,
        airborne_walk_speed: f32,
        airborne_motions: Vec<(u16, Option<u16>)>,
        hover_height: f32,
        initial_actions: Range<EnemyChoiceId>,
        final_actions: Range<EnemyChoiceId>,
    },
}

#[derive(Debug, Default, Clone)]
pub(crate) struct State {
    initialized: bool,
    station: usize,
    pub(crate) transformation: Stage,
    weapon_group: Option<u8>,
    dropped_weapon: Option<DroppedWeapon>,
    /// A fresh hurt pose can already have entered the knockdown controller.
    pub(crate) hurt_pending: bool,
}

#[derive(Debug, Clone)]
struct DroppedWeapon {
    world: Matrix,
    vertical_speed: f32,
}

impl PreparedBattle {
    pub(crate) fn validate_enemy_behaviors(&self) -> Result<()> {
        for setup in &self.resources.actor_setup {
            if let Some(decision) = &setup.enemy_decision
                && let Some(behavior) = &decision.behavior
            {
                behavior.validate(decision.choices.len())?;
            }
        }
        Ok(())
    }
}

impl EnemyBehavior {
    fn validate(&self, count: usize) -> Result<()> {
        let positive = |x: f32| x.is_finite() && x > 0.;
        let station =
            |s: &EnemyStation| s.heading.is_finite() && s.position.iter().all(|v| v.is_finite());
        let stages = |a: &Range<EnemyChoiceId>, b: &Range<EnemyChoiceId>| {
            !a.is_empty()
                && !b.is_empty()
                && a.end.0 <= count
                && b.end.0 <= count
                && (a.end <= b.start || b.end <= a.start)
        };
        let (valid, message) = match self {
            HealthRecoil { hp_percent, .. } => {
                (*hp_percent <= 100, "invalid enemy recoil threshold")
            }
            Retreat {
                hp_percent,
                after_ticks,
            } => (
                *hp_percent <= 100 && *after_ticks > 0,
                "invalid enemy retreat threshold",
            ),
            HealthStage {
                hp_percent,
                initial_station,
                initial_actions,
                final_actions,
                ..
            } => (
                *hp_percent <= 100
                    && station(initial_station)
                    && stages(initial_actions, final_actions),
                "invalid enemy health stage",
            ),
            CarriedAnimationRate { rate, .. } => {
                (positive(*rate), "invalid carried animation rate")
            }
            ReplaceWeapon {
                action,
                disabled_action,
                source,
                destination,
                hide_at,
                replace_at,
            } => (
                action.0 < count
                    && disabled_action.0 < count
                    && source != destination
                    && hide_at < replace_at,
                "invalid enemy weapon replacement",
            ),
            ThreeStations {
                action,
                rearm_ticks,
                change_at,
                stations,
            } => (
                action.0 < count
                    && *rearm_ticks > 0
                    && *change_at > 0
                    && stations.iter().all(station),
                "invalid enemy station behavior",
            ),
            ActionWeapons {
                groups,
                actions,
                idle_group,
                anchors,
                drop_on_hurt,
                ..
            } => {
                let drop_ok = drop_on_hurt.is_none_or(|(d, _)| {
                    d.slot.is_primary()
                        && d.hp_percent <= 100
                        && positive(d.upward_speed)
                        && positive(-d.gravity)
                        && d.pitch.is_finite()
                });
                let bound = actions
                    .iter()
                    .flatten()
                    .chain(idle_group)
                    .all(|&g| usize::from(g) < groups.len());
                let weapons = groups.iter().all(|group| {
                    let mut occupied = [false; WeaponSlot::PRIMARY.len()];
                    !group.is_empty()
                        && group.iter().all(|w| {
                            w.slot.is_some_and(|s| {
                                s.is_primary()
                                    && !std::mem::replace(&mut occupied[usize::from(s.0)], true)
                            })
                        })
                });
                (
                    actions.len() == count && !anchors.is_empty() && drop_ok && bound && weapons,
                    "invalid enemy action weapon groups",
                )
            }
            ModelParts { bone_scales } => {
                let mut dimensions = bone_scales.iter().flat_map(|(_, scale)| scale);
                (
                    dimensions.all(|v| v.is_finite() && *v >= 0.),
                    "invalid enemy part scale",
                )
            }
            Transformation {
                reveal_hp_percent,
                airborne_hp_percent,
                airborne_walk_speed,
                hover_height,
                initial_actions,
                final_actions,
                ..
            } => (
                *reveal_hp_percent <= 100
                    && airborne_hp_percent <= reveal_hp_percent
                    && positive(*airborne_walk_speed)
                    && hover_height.is_finite()
                    && *hover_height >= 0.
                    && stages(initial_actions, final_actions),
                "invalid enemy transformation",
            ),
        };
        ensure!(valid, "{message}");
        Ok(())
    }
}

impl Actor {
    pub(crate) fn take_station(&mut self, station: &EnemyStation) {
        self.position = station.position;
        self.heading = station.heading;
    }
}

impl ActorTask {
    fn enemy_attack(&self) -> Option<&crate::action::Sequence> {
        let (_, sequence) = self.action()?;
        (sequence.activity() == Activity::Action).then_some(sequence)
    }
}

impl Battle {
    pub(crate) fn advance_enemy_behavior(&mut self, i: usize, action_advanced: bool) -> Result<()> {
        let Some(decision) = &self.prepared.actor_setup[i].enemy_decision else {
            return Ok(());
        };
        let Some(behavior) = &decision.behavior else {
            return Ok(());
        };
        // Only weapon replacement and station changes observe attack substeps before contact resolution.
        let extra = self.action_substep.is_some();
        if extra && !matches!(behavior, ReplaceWeapon { .. } | ThreeStations { .. }) {
            return Ok(());
        }
        let combat = self.phase() == crate::BattlePhase::Combat;
        let actor = ActorId(i as u8);
        let owner = &mut self.actors[i];
        let runtime = &mut self.runtime[i];
        let models = &mut self.model_requests;
        let hit = !extra && std::mem::take(&mut runtime.enemy_behavior.hurt_pending);
        let hurt = hit || matches!(runtime.task(), ActorTask::Hurt { .. });
        let attack = runtime.task().enemy_attack().map(|s| (s.action, s.age));
        let age_of = |row: EnemyChoiceId| {
            attack
                .filter(|(action, _)| *action == decision.choices[row.0].action)
                .map(|(_, age)| age)
        };
        let state = &mut runtime.enemy_behavior;
        if !state.initialized {
            // Static model and station bindings run once. Recoil waits until
            // the first qualifying health sample before latching its settings.
            match behavior {
                HealthRecoil {
                    hp_percent,
                    knockdown_immune,
                    clear_pending_on_hit,
                } => {
                    if owner.hp_percent() > i16::from(*hp_percent) {
                        return Ok(());
                    }
                    let profile = &mut owner.reaction.profile;
                    profile.can_knock_down = !*knockdown_immune;
                    profile.can_launch &= !*knockdown_immune;
                    profile.clear_pending = *clear_pending_on_hit;
                }
                CarriedAnimationRate { slot, rate } => models.push(Model::WeaponAnimationRate {
                    actor,
                    slot: *slot,
                    rate: *rate,
                }),
                ModelParts { bone_scales } => models.push(Model::BoneScales {
                    actor,
                    scales: bone_scales.clone(),
                }),
                Transformation { revealed_bones, .. } => {
                    models.push(actor.reveal_bones(revealed_bones, false))
                }
                ThreeStations { .. } => {
                    owner.movement.steering.unrestricted_arena = true;
                    state.initialized = true;
                    return Ok(());
                }
                _ => {}
            }
            state.initialized = true;
        }
        match behavior {
            HealthStage {
                initial_station, ..
            } if combat && state.transformation != Stage::Shifted => {
                owner.take_station(initial_station)
            }
            ActionWeapons {
                drop_on_hurt: Some((drop, anchor)),
                ..
            } => {
                if let Some(falling) = &mut state.dropped_weapon {
                    let y = &mut falling.world[3][1];
                    if *y <= 0. {
                        return Ok(());
                    }
                    *y = (*y + falling.vertical_speed).max(0.);
                    falling.vertical_speed += drop.gravity;
                } else if hurt && owner.hp > 0 && owner.hp_percent() <= i16::from(drop.hp_percent) {
                    let models = self
                        .models
                        .as_ref()
                        .context("dropped weapon has no models")?;
                    let position = models.draw_anchor(actor, *anchor)?;
                    let rotation = glam::Quat::from_euler(
                        glam::EulerRot::YXZ,
                        owner.heading.to_radians(),
                        drop.pitch.to_radians(),
                        0.,
                    );
                    let world = glam::Mat4::from_rotation_translation(rotation, position.into());
                    state.dropped_weapon = Some(DroppedWeapon {
                        world: world.to_cols_array_2d(),
                        vertical_speed: drop.upward_speed,
                    });
                }
                if let Some(falling) = &state.dropped_weapon {
                    models.push(Model::DropWeapon {
                        actor,
                        slot: drop.slot,
                        world: falling.world,
                    });
                }
            }
            ReplaceWeapon {
                action,
                hide_at,
                replace_at,
                source,
                destination,
                ..
            } if state.transformation != Stage::WeaponReplaced => {
                let Some(age) = age_of(*action) else {
                    return Ok(());
                };
                if age == *hide_at {
                    models.push(Model::Weapon {
                        actor,
                        slot: Some(*destination),
                        visible: false,
                    });
                } else if age == *replace_at {
                    models.push(Model::MoveWeapon {
                        actor,
                        source: *source,
                        destination: *destination,
                    });
                    state.transformation = Stage::WeaponReplaced;
                }
            }
            ThreeStations {
                action,
                rearm_ticks,
                stations,
                change_at,
            } => {
                if !extra && self.update.is_multiple_of(*rearm_ticks) {
                    runtime.used_enemy_choices.retain(|id| id != action);
                }
                // Common behavior sees the completed tick before contact commits.
                // A held tick repeats the transition through hit stop.
                if (!extra || action_advanced)
                    && age_of(*action)
                        .is_some_and(|age| age + u32::from(action_advanced) == *change_at)
                {
                    state.station = (state.station + 1) % stations.len();
                }
                owner.take_station(&stations[state.station]);
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn advance_action_weapons(&mut self, cues: &mut Vec<Cue>) -> Result<()> {
        for (i, setup) in self.prepared.actor_setup.iter().enumerate() {
            let Some(decision) = &setup.enemy_decision else {
                continue;
            };
            let Some(ActionWeapons {
                groups,
                actions,
                idle_group,
                effect,
                anchors,
                ..
            }) = &decision.behavior
            else {
                continue;
            };
            let runtime = &mut self.runtime[i];
            let group = if let Some(s) = runtime.task().enemy_attack() {
                // Age already advanced. Admission keeps the old weapons.
                if s.age <= 1 || s.pose_blend.is_some() {
                    continue;
                }
                let row = decision
                    .choices
                    .iter()
                    .position(|choice| choice.action == s.action);
                row.and_then(|row| actions[row])
            } else {
                *idle_group
            };
            if runtime.enemy_behavior.weapon_group == group {
                continue;
            }
            let owner = ActorId(i as u8);
            let actor = &self.actors[i];
            let models = self
                .models
                .as_mut()
                .context("action weapons have no models")?;
            let quiet = group.is_some() && group == *idle_group;
            let origins = anchors
                .iter()
                .filter(|_| !quiet)
                .map(|&a| models.draw_anchor(owner, a))
                .collect::<Result<Vec<_>>>()?;
            let weapons = group
                .map(|n| groups[usize::from(n)].as_slice())
                .unwrap_or_default();
            models.select_primary_weapons(owner, weapons)?;
            runtime.enemy_behavior.weapon_group = group;
            for origin in origins {
                let mut request = effect.at(owner, owner, origin, actor.heading);
                request.scale = actor.effect_scale;
                cues.push(Cue::InitializedEffect(request));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActionKey, ActionRequest, BattleClock, BattleInput, Models, Side};
    use resonance_content::animation::{Bone, Skeleton, Transform};
    use std::{collections::BTreeMap, sync::Arc};

    #[test]
    fn station_change_uses_the_completed_action_tick_and_holds_through_hit_stop() -> Result<()> {
        let owner = ActorId(1);
        let mut prepared = crate::tests::prepared(
            vec![
                crate::tests::actor(Side::Party),
                crate::tests::actor(Side::Enemy),
            ],
            20,
        );
        prepared.actors[0].position = [-300., 0., 0.];
        let changing = prepared.resources.actions.insert(crate::tests::action(20));
        for action in [ActionKey(0), changing] {
            crate::tests::assign_action(&mut prepared, owner.index(), action);
        }
        let stations = [100., 200., 300.].map(|x| EnemyStation {
            position: [x, 0., 0.],
            heading: 0.,
        });
        prepared.resources.actor_setup[owner.index()]
            .enemy_decision
            .as_mut()
            .unwrap()
            .behavior = Some(EnemyBehavior::ThreeStations {
            action: EnemyChoiceId(1),
            rearm_ticks: 900,
            stations,
            change_at: 3,
        });
        let prepared = crate::PreparedBattle::new(
            prepared
                .actors
                .into_iter()
                .zip(prepared.resources.actor_setup)
                .collect(),
            prepared.resources.actions,
            1,
        )?;
        assert_eq!(
            prepared.actors[owner.index()].position,
            stations[0].position
        );
        let mut battle = prepared.finish()?;
        battle.step(BattleInput::default())?;
        battle.start_admitted_action(
            ActionRequest {
                actor: owner,
                action: changing,
                target: ActorId(0),
            },
            &mut Vec::new(),
        )?;
        let step = |battle: &mut Battle, age: u32, station: usize| -> Result<()> {
            battle.step(BattleInput::default())?;
            let (_, sequence) = battle.runtime[owner.index()].task().action().unwrap();
            assert_eq!(sequence.age, age);
            assert_eq!(
                battle.actors[owner.index()].position,
                stations[station].position
            );
            Ok(())
        };
        step(&mut battle, 1, 0)?;
        let mut hasted = battle.clone();
        hasted.actors[owner.index()].haste = crate::ActionRate::new(100, 1);
        step(&mut hasted, 3, 1)?;
        step(&mut hasted, 4, 1)?;
        step(&mut battle, 2, 0)?;
        battle.actors[owner.index()].hit_stop = 2;
        step(&mut battle, 2, 0)?;
        step(&mut battle, 2, 0)?;
        step(&mut battle, 3, 1)?;
        battle.actors[owner.index()].hit_stop = 2;
        step(&mut battle, 3, 2)?;
        step(&mut battle, 3, 0)?;
        step(&mut battle, 4, 0)?;
        Ok(())
    }

    #[test]
    fn broken_weapon_moves_the_spare_and_keeps_its_contacts_for_the_next_attack() -> Result<()> {
        let owner = ActorId(1);
        let mut prepared = crate::tests::prepared(
            vec![
                crate::tests::actor(Side::Party),
                crate::tests::actor(Side::Enemy),
            ],
            20,
        );
        let next = prepared.resources.actions.insert(crate::tests::action(20));
        let mut break_action = crate::tests::action(173);
        crate::tests::attack_mut(&mut break_action).recovery = 30;
        let breaking = prepared.resources.actions.insert(break_action);
        for action in [ActionKey(0), next, breaking] {
            crate::tests::assign_action(&mut prepared, owner.index(), action);
        }
        prepared.resources.actor_setup[owner.index()]
            .enemy_decision
            .as_mut()
            .unwrap()
            .behavior = Some(EnemyBehavior::ReplaceWeapon {
            action: EnemyChoiceId(2),
            hide_at: 57,
            replace_at: 158,
            source: WeaponSlot(1),
            destination: WeaponSlot(0),
            disabled_action: EnemyChoiceId(0),
        });
        let mut battle = prepared.finish()?;
        let bone = |name: &str, x| Bone {
            name: name.into(),
            parent: None,
            parent_transform: None,
            shadow_bounds: true,
            bind: Transform {
                translation: [x, 0., 0.],
                ..Default::default()
            },
        };
        let mut model = crate::tests::model_definition(7, [(0, 100.)]);
        model.skeleton.bones.push(bone("hand", 20.));
        for (slot, resource, attachment, bones) in [
            (0, 8, 1, vec![bone("at00_near", 10.), bone("at00_far", 20.)]),
            (
                1,
                9,
                0,
                vec![
                    bone("root", 0.),
                    bone("at00_tip", 70.),
                    bone("at00_tip", 120.),
                ],
            ),
        ] {
            model.weapons.push(Arc::new(crate::WeaponDefinition::new(
                WeaponSlot(slot),
                attachment,
                vec![crate::WeaponLayerDefinition {
                    resource: ResourceId(resource),
                    skeleton: Skeleton { bones },
                    motions: BTreeMap::new(),
                    playback: crate::WeaponPlayback::Rigid,
                    secondary_motion: vec![],
                    texture_animation: None,
                }],
                vec![],
            )?));
        }
        let anchors = model.contact_group_anchors(0);
        assert_eq!(anchors.len(), 2);
        let anchor = anchors[0];
        battle.set_models(Models::new(
            battle.actors(),
            vec![None, Some(Arc::new(model))],
            BTreeMap::new(),
            resonance_content::diagnostics::Diagnostics::new(true),
        )?);
        battle.start_admitted_action(
            ActionRequest {
                actor: owner,
                action: breaking,
                target: ActorId(0),
            },
            &mut Vec::new(),
        )?;
        let step = |battle: &mut Battle| -> Result<crate::BattleFrame> {
            let mut frame = battle.step(BattleInput::default())?;
            battle.advance_models(&mut frame, BattleClock::Running, false)?;
            Ok(frame)
        };
        for age in 0..=240 {
            if age == 157 {
                let mut hasted = battle.clone();
                hasted.actors[owner.index()].haste = crate::ActionRate::new(100, 1);
                assert_eq!(step(&mut hasted)?.weapons.len(), 1);
                assert!(!hasted.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));
            }
            let frame = step(&mut battle)?;
            if age < 158 {
                assert_eq!(frame.weapons.len(), 2);
                assert_eq!(frame.weapons[0].resource, ResourceId(8));
                assert_eq!(frame.weapons[0].visible, age < 57);
                assert!(frame.weapons[1].visible);
                assert!(battle.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));
            } else {
                assert_eq!(frame.weapons.len(), 1);
                let replacement = &frame.weapons[0];
                assert_eq!(
                    (replacement.slot, replacement.resource),
                    (Some(WeaponSlot(0)), ResourceId(9))
                );
                assert!(replacement.visible);
                assert_eq!(
                    replacement.world,
                    resonance_content::animation::multiply(
                        frame.models[0].world,
                        frame.models[0].bones[1],
                    ),
                );
                let expected =
                    resonance_content::animation::transform_point(replacement.world, [70., 0., 0.]);
                assert_eq!(battle.models().unwrap().anchor(owner, anchor)?, expected);
                assert_eq!(
                    battle.models().unwrap().anchor(owner, anchors[1])?,
                    resonance_content::animation::transform_point(
                        replacement.world,
                        [120., 0., 0.]
                    ),
                );
                assert!(!battle.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));
            }
            if age >= 173 {
                if battle.activity(owner) == Activity::Idle {
                    break;
                }
                assert_eq!(battle.activity(owner), Activity::Recovering);
            }
        }
        assert_eq!(battle.activity(owner), Activity::Idle);
        battle.start_admitted_action(
            ActionRequest {
                actor: owner,
                action: next,
                target: ActorId(0),
            },
            &mut Vec::new(),
        )?;
        for _ in 0..=20 {
            let mut frame = step(&mut battle)?;
            assert_eq!(frame.weapons.len(), 1);
            assert_eq!(
                (frame.weapons[0].slot, frame.weapons[0].resource),
                (Some(WeaponSlot(0)), ResourceId(9))
            );
            assert!(frame.weapons[0].visible);
            let expected = resonance_content::animation::transform_point(
                frame.weapons[0].world,
                [70., 0., 0.],
            );
            assert_eq!(battle.models().unwrap().anchor(owner, anchor)?, expected);
            assert_eq!(
                battle.models().unwrap().anchor(owner, anchors[1])?,
                resonance_content::animation::transform_point(
                    frame.weapons[0].world,
                    [120., 0., 0.]
                ),
            );
            let weapons = frame.weapons.clone();
            battle.advance_models(&mut frame, BattleClock::Held, false)?;
            assert_eq!(frame.weapons, weapons);
        }
        Ok(())
    }
}
