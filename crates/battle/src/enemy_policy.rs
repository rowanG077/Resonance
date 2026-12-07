//! Persistent enemy behavior independent of the selected attack.
use crate::{
    Activity, Actor, ActorId, Battle, Cue, EnemyChoiceId, ModelRequest as Model, WeaponSlot,
    enemy_transformation::State as Stage, state::ActorTask,
};
#[cfg(test)]
use crate::{PreparedBattle, ResourceId};
use anyhow::{Context, Result};
use resonance_content::battle_action::EnemyBehavior::*;
use resonance_content::requirements;
use resonance_content::{
    animation::Matrix,
    battle_action::{EnemyStation, WeaponDrop},
};
use std::{ops::Range, sync::Arc};

pub type EnemyWeapons = resonance_content::battle_action::EnemyWeapons<
    Arc<crate::WeaponDefinition>,
    crate::EffectAppearance,
    crate::MeleeAnchor,
    (WeaponDrop, crate::MeleeAnchor),
>;

pub type EnemyBehavior = resonance_content::battle_action::EnemyBehavior<
    Option<u16>,
    Vec<(u16, [f32; 3])>,
    Vec<u16>,
    EnemyWeapons,
>;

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

pub(crate) fn validate(behavior: &EnemyBehavior, count: usize) -> Result<()> {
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
    match behavior {
        HealthRecoil { hp_percent, .. } => {
            requirements!("invalid enemy recoil threshold" => *hp_percent <= 100);
        }
        Retreat {
            hp_percent,
            after_ticks,
        } => {
            requirements!("invalid enemy retreat threshold" =>
                *hp_percent <= 100, *after_ticks > 0
            );
        }
        HealthStage {
            hp_percent,
            initial_station,
            initial_actions,
            final_actions,
            ..
        } => {
            requirements!("invalid enemy health stage" =>
                *hp_percent <= 100, station(initial_station),
                stages(initial_actions, final_actions)
            );
        }
        CarriedAnimationRate { rate, .. } => {
            requirements!("invalid carried animation rate" => positive(*rate));
        }
        ReplaceWeapon {
            action,
            disabled_action,
            source,
            destination,
            hide_at,
            replace_at,
        } => {
            requirements!("invalid enemy weapon replacement" =>
                action.0 < count, disabled_action.0 < count,
                source != destination, hide_at < replace_at
            );
        }
        ThreeStations {
            action,
            rearm_ticks,
            change_at,
            stations,
        } => {
            requirements!("invalid enemy station behavior" =>
                action.0 < count, *rearm_ticks > 0, *change_at > 0, stations.iter().all(station)
            );
        }
        ActionWeapons(EnemyWeapons {
            groups,
            actions,
            idle_group,
            anchors,
            drop_on_hurt,
            ..
        }) => {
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
            requirements!("invalid enemy action weapon groups" =>
                actions.len() == count, !anchors.is_empty(), drop_ok, bound, weapons
            );
        }
        ModelParts { bone_scales } => {
            let mut dimensions = bone_scales.iter().flat_map(|(_, scale)| scale);
            requirements!("invalid enemy part scale" =>
                dimensions.all(|v| v.is_finite() && *v >= 0.)
            );
        }
        Transformation {
            reveal_hp_percent,
            airborne_hp_percent,
            airborne_walk_speed,
            hover_height,
            initial_actions,
            final_actions,
            ..
        } => {
            requirements!("invalid enemy transformation" =>
                *reveal_hp_percent <= 100, airborne_hp_percent <= reveal_hp_percent,
                positive(*airborne_walk_speed), hover_height.is_finite(), *hover_height >= 0.,
                stages(initial_actions, final_actions)
            );
        }
    }
    Ok(())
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
        // Only weapon replacement and station changes see pre-contact attack substeps.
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
            ActionWeapons(EnemyWeapons {
                drop_on_hurt: Some((drop, anchor)),
                ..
            }) => {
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
                if age == u32::from(*hide_at) {
                    models.push(Model::Weapon {
                        actor,
                        slot: Some(*destination),
                        visible: false,
                    });
                } else if age == u32::from(*replace_at) {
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
                if !extra && self.update.is_multiple_of(u64::from(*rearm_ticks)) {
                    runtime.used_enemy_choices.retain(|id| id != action);
                }
                // Common behavior sees the completed tick before contact commits.
                // A held tick repeats the transition through hit stop.
                if (!extra || action_advanced)
                    && age_of(*action).is_some_and(|age| {
                        age + u32::from(action_advanced) == u32::from(*change_at)
                    })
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
            let Some(ActionWeapons(EnemyWeapons {
                groups,
                actions,
                idle_group,
                effect,
                anchors,
                ..
            })) = &decision.behavior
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
pub(crate) mod tests {
    use super::*;
    use crate::{
        ActionKey, BattleClock, Side,
        tests::{actor, models, scenario::Step::Tick},
    };
    use resonance_content::animation::{Bone, Skeleton, Transform, multiply, transform_point};
    use std::sync::Arc;

    pub(crate) fn opponent(enemy: Actor, ticks: &[u16], behavior: EnemyBehavior) -> PreparedBattle {
        let mut prepared = crate::tests::prepared([actor(Side::Party), enemy], ticks[0]);
        for &duration in &ticks[1..] {
            prepared
                .resources
                .actions
                .insert(crate::tests::action(duration));
        }
        for i in 0..ticks.len() {
            crate::tests::assign_action(&mut prepared, 1, ActionKey(i));
        }
        prepared.resources.enemy_mut(1).behavior = Some(behavior);
        prepared
    }

    /// Re-enter via construction so authored stations take effect before the opening frame.
    pub(crate) fn restage(prepared: PreparedBattle) -> Result<PreparedBattle> {
        let actors = prepared
            .actors
            .into_iter()
            .zip(prepared.resources.actor_setup);
        PreparedBattle::new(actors.collect(), prepared.resources.actions, 1)
    }

    #[test]
    fn station_change_uses_the_completed_action_tick_and_holds_through_hit_stop() -> Result<()> {
        let owner = ActorId(1);
        let changing = ActionKey(1);
        let stations = [100., 200., 300.].map(|x| EnemyStation {
            position: [x, 0., 0.],
            heading: 0.,
        });
        let behavior = ThreeStations {
            action: EnemyChoiceId(1),
            rearm_ticks: 900,
            stations,
            change_at: 3,
        };
        let mut prepared = opponent(actor(Side::Enemy), &[20, 20], behavior);
        prepared.actors[0].position = [-300., 0., 0.];
        let prepared = restage(prepared)?;
        assert_eq!(prepared.actors[owner].position, stations[0].position);
        let mut battle = prepared.finish()?;
        battle.idle()?;
        battle.start_admitted_action(owner.request(changing, ActorId(0)), &mut Vec::new())?;
        let trace = |battle: &mut Battle, visits: &[(u32, usize)]| {
            let rows = visits
                .iter()
                .map(|&(age, slot)| (Tick, (age, stations[slot].position)));
            battle.trace(rows, |b, _| {
                (
                    b.actor_sequence(owner).unwrap().1.age,
                    b.actors[owner].position,
                )
            })
        };
        trace(&mut battle, &[(1, 0)])?;
        let mut hasted = battle.clone();
        hasted.actors[owner].haste = crate::ActionRate::new(100, 1);
        trace(&mut hasted, &[(3, 1), (4, 1)])?;
        trace(&mut battle, &[(2, 0)])?;
        for visits in [[(2, 0), (2, 0), (3, 1)], [(3, 2), (3, 0), (4, 0)]] {
            battle.actors[owner].hit_stop = 2;
            trace(&mut battle, &visits)?;
        }
        Ok(())
    }

    #[test]
    fn broken_weapon_moves_the_spare_and_keeps_its_contacts_for_the_next_attack() -> Result<()> {
        let owner = ActorId(1);
        let next = ActionKey(1);
        let breaking = ActionKey(2);
        let behavior = ReplaceWeapon {
            action: EnemyChoiceId(2),
            hide_at: 57,
            replace_at: 158,
            source: WeaponSlot(1),
            destination: WeaponSlot(0),
            disabled_action: EnemyChoiceId(0),
        };
        let mut prepared = opponent(actor(Side::Enemy), &[20, 20, 173], behavior);
        prepared.attack_mut(breaking.0).recovery = 30;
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
        let first = vec![bone("at00_near", 10.), bone("at00_far", 20.)];
        let spare = vec![
            bone("root", 0.),
            bone("at00_tip", 70.),
            bone("at00_tip", 120.),
        ];
        for (slot, attachment, bones) in [(0, 1, first), (1, 0, spare)] {
            let mut layer = model.rigid_layer(slot);
            layer.skeleton = Skeleton { bones };
            let weapon =
                crate::WeaponDefinition::new(WeaponSlot(slot), attachment, vec![layer], vec![])?;
            model.weapons.push(Arc::new(weapon));
        }
        let anchors = model.contact_group_anchors(0);
        assert_eq!(anchors.len(), 2);
        battle.set_models(models(battle.actors(), [None, Some(Arc::new(model))])?);
        battle.start_admitted_action(owner.request(breaking, ActorId(0)), &mut Vec::new())?;
        let check_spare = |b: &Battle, frame: &crate::BattleFrame| -> Result<()> {
            assert_eq!(frame.weapons.len(), 1);
            let weapon = &frame.weapons[0];
            resonance_content::observe!(
                (weapon.slot, weapon.resource) => (Some(WeaponSlot(0)), ResourceId(9)),
                weapon.visible,
            );
            for (&anchor, x) in anchors.iter().zip([70., 120.]) {
                let expected = transform_point(weapon.world, [x, 0., 0.]);
                assert_eq!(b.models().unwrap().anchor(owner, anchor)?, expected);
            }
            Ok(())
        };
        for age in 0..=240 {
            if age == 157 {
                let mut hasted = battle.clone();
                hasted.actors[owner].haste = crate::ActionRate::new(100, 1);
                assert_eq!(hasted.model_step(Tick, false)?.weapons.len(), 1);
                assert!(!hasted.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));
            }
            let frame = battle.model_step(Tick, false)?;
            if age < 158 {
                assert_eq!(frame.weapons.len(), 2);
                assert_eq!(frame.weapons[0].resource, ResourceId(8));
                assert_eq!(frame.weapons[0].visible, age < 57);
                assert!(frame.weapons[1].visible);
                assert!(battle.enemy_behavior_allows_choice(owner, EnemyChoiceId(0)));
            } else {
                check_spare(&battle, &frame)?;
                let body = &frame.models[0];
                assert_eq!(frame.weapons[0].world, multiply(body.world, body.bones[1]));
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
        battle.start_admitted_action(owner.request(next, ActorId(0)), &mut Vec::new())?;
        for _ in 0..=20 {
            let mut frame = battle.model_step(Tick, false)?;
            check_spare(&battle, &frame)?;
            let weapons = frame.weapons.clone();
            battle.advance_models(&mut frame, BattleClock::Held, false)?;
            assert_eq!(frame.weapons, weapons);
        }
        Ok(())
    }
}
