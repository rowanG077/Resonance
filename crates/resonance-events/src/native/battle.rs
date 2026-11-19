use super::*;
use crate::battle::{DefeatPolicy, Encounter, Setup};
use resonance_content::{
    battle_rules::{Formation, FormationPool},
    battle_stage::document::Definition as Arena,
    music::Definition as Music,
};
use symphonia_constants::BattleMusicSelection;
use symphonia_script_vm::NativeValue;

impl NativeHost<'_> {
    pub(super) fn request_enemy_battle(
        &mut self,
        _: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let symbol = match &args[0] {
            NativeValue::Scalar(id) => *id,
            _ => {
                let owner = self.character(&args[0])?;
                self.world
                    .party_actor(&owner)?
                    .ok_or("battle actor is missing")?
            }
        };
        let enemy = self
            .world
            .actors
            .get(&symbol)
            .and_then(|actor| actor.enemy.as_ref())
            .ok_or("battle symbol is missing")?;
        let setup = Setup {
            encounter: Encounter::Pool(self.resources.key::<FormationPool>(
                &NativeValue::Scalar(i32::from(enemy.event_parameters[0])),
            )?),
            arena: self
                .resources
                .key::<Arena>(&NativeValue::Scalar(i32::from(enemy.event_parameters[1])))?,
            native_arena: Some(enemy.event_parameters[1] as u16),
            defeat: DefeatPolicy::from_script(args[1].as_scalar()?),
            music: None,
            route: [0; 5],
        };
        let request = self
            .world
            .request_symbol_battle(self.resources, symbol, setup)?;
        *self.wait = Some(Wait::Battle(request.operation));
        Ok(NativeResult::Suspend)
    }

    pub(super) fn request_battle(
        &mut self,
        op: NativeCall,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        require(self.world.battle_request.is_none(), "nested battle request")?;
        require(self.world.party.is_some(), "battle requires a party")?;
        let (music, route) = if op == NativeCall::StartBattleSimple {
            (None, [0; 5])
        } else {
            (
                match &args[3] {
                    NativeValue::Scalar(selector)
                        if BattleMusicSelection::try_from(*selector).is_ok() =>
                    {
                        None
                    }
                    value => Some(self.resources.key::<Music>(value)?),
                },
                args[4..9]
                    .iter()
                    .map(NativeValue::as_scalar)
                    .collect::<Result<Vec<_>, _>>()?
                    .try_into()
                    .unwrap(),
            )
        };
        let setup = Setup {
            encounter: Encounter::Formation(self.resources.key::<Formation>(&args[0])?),
            arena: self.resources.key::<Arena>(&args[1])?,
            native_arena: match &args[1] {
                NativeValue::Scalar(id) => {
                    Some(u16::try_from(*id).map_err(|_| "invalid battle arena ID")?)
                }
                _ => None,
            },
            defeat: DefeatPolicy::from_script(args[2].as_scalar()?),
            route,
            music,
        };
        let request = self.world.request_battle(setup)?;
        *self.wait = Some(Wait::Battle(request.operation));
        Ok(NativeResult::Suspend)
    }
}
