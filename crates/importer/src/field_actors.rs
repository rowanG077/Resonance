//! Model and animation selectors from field scripts.
use symphonia_constants::FieldAnimationId;
use symphonia_script::{NativeCall, Op, Program, scenario};

pub fn service_models(program: &Program, analysis: &scenario::Analysis) -> Vec<u32> {
    let mut save_point = false;
    let mut treasures = false;
    for &pc in analysis.instructions.keys() {
        let Some((op, _)) = program.instruction(pc) else {
            continue;
        };
        save_point |= [
            NativeCall::CreateSavePoint,
            NativeCall::CreateSealedSavePoint,
        ]
        .into_iter()
        .any(|call| op == Op::Native(call as u8));
        treasures |= op == Op::Native(NativeCall::CreateTreasureChest as u8);
    }
    let mut resources = Vec::new();
    if save_point {
        resources.push(resonance_content::field::SAVE_POINT_RESOURCE);
    }
    if treasures {
        resources
            .extend((0..3).map(|kind| resonance_content::field::TREASURE_RESOURCE_BASE + kind));
    }
    resources
}

pub fn animation_name(id: u32) -> String {
    FieldAnimationId::try_from(id)
        .ok()
        .and_then(FieldAnimationId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let group = id >> 16;
            if (3..=11).contains(&group) {
                let party = [
                    "lloyd", "colette", "genis", "raine", "sheena", "zelos", "presea", "regal",
                    "kratos",
                ];
                format!(
                    "characters/{}/unassigned-motion-{}",
                    party[group as usize - 3],
                    id as u16
                )
            } else {
                format!("unassigned/motion-{id}")
            }
        })
}
