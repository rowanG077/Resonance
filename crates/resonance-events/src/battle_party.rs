//! Optional relaxation of active-lineup checks in field events.
use crate::native::NativeHost;
use symphonia_script::vm::{Memory, NativeResult, NativeValue};
use symphonia_script::{NativeCall, Op, Program};

// Host extension, outside the field script's native service catalogue.
pub(crate) const BATTLE_PARTY_CHECK: u8 = 0xf5;
const ACTIVE_PARTY_SIZE: i32 = 4;

pub(crate) fn specialize(program: &mut Program) {
    // Only specialize the reserve predicate: FindPartyMember(character) > 4.
    // Membership checks and reads of formation slots retain their usual meaning.
    program.specialize_native(
        NativeCall::FindPartyMember as u8,
        BATTLE_PARTY_CHECK,
        &[Op::Push(ACTIVE_PARTY_SIZE), Op::Calculate(0x24)],
    );
}

impl NativeHost<'_> {
    pub(crate) fn battle_party_check(
        &mut self,
        args: &[NativeValue],
        _: &mut Memory,
    ) -> Result<NativeResult, String> {
        let result = self.find_party_member(&args[0])?;
        if self
            .world
            .party
            .as_ref()
            .is_some_and(|party| party.settings.preferences.flexible_battle_party)
            && !matches!(&args[0],NativeValue::Scalar(value) if *value & !0xffff != 0)
            && let NativeResult::Continue(Some(position)) = result
        {
            return Ok(NativeResult::Continue(Some(
                position.min(ACTIVE_PARTY_SIZE),
            )));
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameWorld, ResourceLibrary,
        bytecode::{native, store_expr},
        party::{Party, tests::native_data},
        prepare_field_program,
        scene::{self, Timeline, fixture},
    };
    use std::sync::Arc;
    use symphonia_script::{Width, vm::NativeAssetResolver};

    // Keep the plain membership expression, the specializable reserve check,
    // and the asset-valued lookup in one program, each in its own global.
    fn queries(character: u8) -> Arc<Program> {
        let find = |code: &mut Vec<u16>, arg| native(code, NativeCall::FindPartyMember, &[arg]);
        let mut code = Vec::new();
        store_expr(&mut code, 0x100, |stack| find(stack, character.into()));
        store_expr(&mut code, 0x104, |stack| {
            find(stack, character.into());
            stack.extend([4, 0x3024]);
        });
        store_expr(&mut code, 0x108, |stack| find(stack, 0x10004));
        code.push(0x20ff);
        let program = scene::program(&code, &[], None);
        Arc::new(prepare_field_program(Arc::unwrap_or_clone(program)))
    }

    #[test]
    fn flexible_battle_party_relaxes_only_reserve_checks() {
        let data = Arc::new(native_data());
        let library = &data.namespace;
        for character in [1u8, 2, 4, 5] {
            let program = queries(character);
            for position in [None, Some(0), Some(3), Some(4), Some(7)] {
                let mut ids: Vec<_> = (1..=9).filter(|&id| id != character).collect();
                if let Some(position) = position {
                    ids.insert(position, character);
                    ids.truncate(8);
                }
                let formation: Vec<_> = ids
                    .iter()
                    .map(|&id| library.native_key(u32::from(id)).unwrap())
                    .collect();
                for flexible in [false, true] {
                    let mut party = Party::new(&data, Default::default()).unwrap();
                    party.formation = formation.clone();
                    party.settings.preferences.flexible_battle_party = flexible;
                    let world = GameWorld {
                        party: Some(party),
                        ..Default::default()
                    };
                    let events =
                        scene::runtime(program.clone(), fixture::resources(data.clone()), world);
                    let reserve = !flexible && position.is_some_and(|p| p >= 4);
                    assert_eq!(events.scalar(0x100), position.map_or(0, |p| p as i32 + 1));
                    assert_eq!(events.scalar(0x104), i32::from(reserve));
                    let slot = events.memory().read_value(0x108, Width::S32).unwrap();
                    assert_eq!(slot, ResourceLibrary::asset(&formation[4]));
                    let asset = slot
                        .asset_ref()
                        .expect("formation query lost character identity");
                    resonance_content::observe!(
                        events.resources().project_native(asset).unwrap() => i32::from(ids[4]),
                        events.party().formation => formation,
                    );
                }
            }
        }
    }
}
