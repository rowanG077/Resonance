//! Live controller, command and item support for menu replay cases.
use super::*;
use resonance_battle::{
    ActionDefinition, ActionDefinitions, ActionKey, Activity, ActorSetup, CompanionDefinition,
    ControlDefinition, ControllerPort, NormalAttack, NormalControl, PreparedAttack,
    PreparedTechnique, TechniqueTarget, item,
};
use resonance_content::battle_profile::{CompanionNormalSelection, CompanionPositioning};

fn attack(actions: &mut ActionDefinitions, normal: Option<NormalAttack>) -> ActionKey {
    let mut attack = PreparedAttack::new(1);
    attack.normal = normal;
    actions.insert(ActionDefinition::attack(
        attack,
        u16::from(normal.is_none()),
    ))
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
    let mut native = Native::encounter(&[1, 2], 2)?;
    native.party.settings.battle_controls = [0; 4];
    native.stock(&[(37, 2)])?;
    // Live control and companion policies let Tech and Strategy commit normally.
    let control = fixture_control(&mut native.actions);
    for actor in &mut native.bindings[..2] {
        actor.item_user = Some(item::User {
            motion: None,
            quick: false,
        });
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
    prepare(&mut native.bindings[0], &mut native.actions)?;
    native.policies.insert(
        lens_id,
        item::Policy {
            effect,
            records_gel_use: false,
            records_potion_use: false,
        },
    );
    let mut f = native.stage(|actors, setup| {
        setup.story = crate::menu::unison::UNLOCK_STORY as u32;
        actors[1].control_slot = ControllerPort::Two;
        actors[2].position = [100., 0., 0.];
        actors[3].position = [200., 0., 0.];
    })?;
    f.enable_commands(enabled);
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
            let fire_ball = technique(&self.live().session, 66)?;
            let request = self.cast_request(user, fire_ball)?;
            self.lifecycle
                .live_mut()
                .world_update(&mut self.battle, request)?;
            for _ in 0..4 {
                self.step()?;
            }
            assert!(matches!(
                self.battle.activity(user),
                Activity::Casting { held: false }
            ));
        }
        let item = native_item_id(&self.live().session, 1)?;
        self.battle.queue_item(use_on_self(user, item))?;
        if !casting {
            self.step()?;
            assert_eq!(self.battle.activity(user), Activity::Item);
        }

        Ok(user)
    }

    pub(in crate::battle::results) fn check_release(&mut self, user: ActorId) -> Result<ItemKey> {
        self.finish_release(600)?;
        assert!(self.battle.pending_item().is_none());

        let item: ItemKey = native_key(&self.live().session, 1)?;
        assert_eq!(self.live().party.items[&item], 1);
        assert_eq!(self.battle.ledger().achievements[user].items, 1);
        assert!(!self.battle.is_diagnostic());
        Ok(item)
    }
}
