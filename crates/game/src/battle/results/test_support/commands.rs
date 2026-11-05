//! Live controller, command and item support for menu replay cases.
use super::*;
use resonance_battle::{
    ActionDefinition, ActionDefinitions, ActionExecution, ActionKey, ActionRequest, Activity,
    ActorSetup, CompanionDefinition, ControlDefinition, ControllerPort, NormalAttack,
    NormalControl, PreparedAttack, PreparedBattle, PreparedTechnique, TechniqueTarget, item,
};
use resonance_content::battle_profile::{CompanionNormalSelection, CompanionPositioning};

fn attack(actions: &mut ActionDefinitions, normal: Option<NormalAttack>) -> ActionKey {
    actions.insert(ActionDefinition {
        normal,
        execution: ActionExecution::Attack(PreparedAttack::new(1)),
        tp_cost: u16::from(normal.is_none()),
    })
}

pub(in crate::battle::results) fn fixture_technique(
    actions: &mut ActionDefinitions,
    id: u32,
    target: TechniqueTarget,
) -> Result<PreparedTechnique> {
    Ok(PreparedTechnique {
        action: attack(actions, None),
        catalogue: technique(native_session(), id)?,
        capabilities: resonance_battle::TechniqueCapabilities {
            target,
            ..Default::default()
        },
        player_range: [0., 1000.],
        ai_range: [0., 1000.],
        element: None,
    })
}

pub(in crate::battle::results) fn fixture_control(
    actions: &mut ActionDefinitions,
) -> Arc<ControlDefinition> {
    Arc::new(ControlDefinition {
        normals: NormalAttack::ALL.map(|kind| NormalControl {
            action: attack(actions, Some(kind)),
            continuation: Default::default(),
            reach: 1.,
            minimum_reach: 0.,
        }),
        walk_speed: 1.,
        run_speed: 2.,
        turn_ticks: 1,
        motions: None,
    })
}

// The same stock row can be assigned a different battle policy by a mod.
pub(in crate::battle::results) fn fixture_with_effect(
    effect: item::Effect,
    enabled: u8,
    prepare: impl FnOnce(&mut ActorSetup, &mut ActionDefinitions) -> Result<()>,
) -> Result<Scenario> {
    let lens_id = native_item_id(native_session(), 37)?;
    let mut f = native_fixture(
        &[1, 2],
        |party, session, menus| {
            party.settings.battle_controls = [0; 4];
            stock_items(party, session, menus, &[(37, 2)])
        },
        |mut actors, setup| {
            setup.story = crate::menu::unison::UNLOCK_STORY as u32;
            actors[1].control_slot = ControllerPort::Two;
            actors[2].position = [100., 0., 0.];
            duplicate_enemy(&mut actors, setup)?;
            actors[3].position = [200., 0., 0.];

            // Live control and companion policies let Tech and Strategy commit normally.
            let mut actions = ActionDefinitions::default();
            let control = fixture_control(&mut actions);
            let mut setups = vec![ActorSetup::default(); actors.len()];
            for actor in &mut setups[..2] {
                actor.control = Some(control.clone());
                actor.companion = Some(CompanionDefinition {
                    tactics: Default::default(),
                    initial_policy: [0; 3],
                    defaults: [1; 3],
                    target_strategies: resonance_battle::TargetPolicy::PARTY,
                    limits: Default::default(),
                    positioning: CompanionPositioning {
                        idle_arrival_distance: 1.,
                        formation_radius: 2.,
                        formation_occupancy_unit: 1.,
                        approach_timeout_ticks: 1,
                    },
                    normal_selection: CompanionNormalSelection {
                        airborne_target_height: 1.,
                    },
                });
            }
            prepare(&mut setups[0], &mut actions)?;
            let user = Some(item::ActorDefinition {
                motion: None,
                quick: false,
            });
            PreparedBattle::new(actors.into_iter().zip(setups).collect(), actions, 1)?
                .with_items(item::Definition {
                    policies: Arc::new(
                        [(
                            lens_id,
                            item::Policy {
                                effect,
                                records_gel_use: false,
                                records_potion_use: false,
                            },
                        )]
                        .into(),
                    ),
                    actors: vec![user, user, None, None],
                    targets: vec![Default::default(); 4],
                })?
                .finish()
        },
    )?;
    f.enable_commands(enabled)?;
    f.enter()?;
    Ok(f)
}

impl Scenario {
    pub(in crate::battle::results) fn shared(
        &mut self,
        input: crate::menu::Input,
    ) -> Result<(BattleFrame, Vec<Event>)> {
        // Slot3 deliberately differs from the slot0 command owner. The physical
        // four-pad merge belongs to presentation; this verifies its game boundary.
        self.command(Input {
            controller: resonance_battle::ControllerPort::Four,
            shared_menu: input,
            ..Default::default()
        })
    }
    // Strategy and Unison must both preserve a live item reservation and chant.
    pub(in crate::battle::results) fn reserve_item(&mut self, casting: bool) -> Result<ActorId> {
        let user = self.leader();
        if casting {
            let target = self
                .battle
                .target(user)
                .context("missing Fire Ball target")?;
            let fire_ball = technique(&self.candidate.session, 66)?;
            let action = self
                .battle
                .prepared_technique(user, fire_ball)
                .unwrap()
                .action;
            self.candidate.world_update(
                &mut self.battle,
                BattleInput::from(ActionRequest {
                    actor: user,
                    action,
                    target,
                }),
            )?;
            for _ in 0..4 {
                step(&mut self.candidate, &mut self.battle)?;
            }
            assert!(matches!(
                self.battle.activity(user),
                Activity::Casting { held: false }
            ));
        }
        let item = native_item_id(&self.candidate.session, 1)?;
        self.battle.queue_item(use_on_self(user, item))?;
        if !casting {
            step(&mut self.candidate, &mut self.battle)?;
            assert_eq!(self.battle.activity(user), Activity::Item);
        }

        Ok(user)
    }

    pub(in crate::battle::results) fn check_release(&mut self, user: ActorId) -> Result<ItemKey> {
        finish_release(&mut self.candidate, &mut self.battle, 600)?;
        assert!(self.battle.pending_item().is_none());

        let item: ItemKey = native_key(&self.candidate.session, 1)?;
        assert_eq!(self.candidate.party.items[&item], 1);
        assert_eq!(self.battle.ledger().items[user.index()], 1);
        assert!(!self.battle.is_diagnostic());
        Ok(item)
    }
}
