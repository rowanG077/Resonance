//! Game corrections use SymphoniaScript statements. Match their instructions
//! before relocating jumps and emitting the editable field source.
use crate::prelude::*;

pub(crate) fn correct(
    id: u16,
    mut replace: impl FnMut(usize, &str, &str) -> Result<()>,
) -> Result<()> {
    match id {
        // Raise the six passengers three units on both legs of the trip.
        55 | 354 => {
            let common = [
                ("Lloyd", 0, "-560+100"),
                ("Genis", -80, "-400+50"),
                ("Sheena", -100, "-300+100"),
            ];
            let others = if id == 55 {
                [
                    ("Colette", 80, "-350"),
                    ("Raine", 24, "-146"),
                    ("Kratos", 0, "-230"),
                ]
            } else {
                [
                    ("Colette", 50, "-500+100"),
                    ("Raine", 0, "-250+50"),
                    ("Kratos", 50, "-350+50"),
                ]
            };
            for (who, x, z) in common.into_iter().chain(others) {
                let actor = format!("characters::CharacterId::{who}");
                let position = |y| format!("native::set_actor_position({actor}, {x}, {y}, {z});");
                replace(1, &position(-45), &position(-48))?;
            }
        }
        // This room has no local camera track. Leave control with the region handlers.
        94 => replace(1, "native::play_camera_track(-1179648,0,1);", "")?,
        // Anchor Shadow's fragments to the player. Update the follower checks
        // too, so collecting one can't trigger its pickup a second time.
        126 | 127 => {
            let get = |v| {
                format!(
                    "argument scenario::ActorProperty::Behavior; vm::native(get_actor_property); push scenario::ActorBehavior::{v}; vm::calculate(not_equal);"
                )
            };
            let set = |v| {
                format!(
                    "argument scenario::ActorProperty::Behavior; argument scenario::ActorBehavior::{v}; vm::native(set_actor_property);"
                )
            };
            let (gets, sets) = if id == 126 { (11, 6) } else { (15, 11) };
            replace(gets, &get("ChasePlayer"), &get("AnchoredToPlayer"))?;
            replace(sets, &set("ChasePlayer"), &set("AnchoredToPlayer"))?;
        }
        // Mirror the right Renegade. Negate the scale on all axes and cancel
        // the Y and Z flips with a half turn. Keep the pose symmetric.
        143 => {
            let guard = |heading| {
                [
                    format!(
                        "native::spawn_actor(2501,-553,1661,103,{heading},memory::i32[0x081C],0,0);"
                    ),
                    format!("native::set_actor_orientation(2501,2,{heading});"),
                    format!("native::set_actor_heading(2501,{heading});"),
                ]
            };
            for (before, after) in guard(260).into_iter().zip(guard(280)) {
                replace(1, &before, &after)?;
            }
            let camera = "native::yield_command(0,3); result = native::select_camera(-2);";
            let mirror = "native::yield_command(0,3);
                result = native::set_actor_property(2501,scenario::ActorProperty::ScaleX,-100);
                result = native::set_actor_property(2501,scenario::ActorProperty::ScaleY,-100);
                result = native::set_actor_property(2501,scenario::ActorProperty::ScaleZ,-100);
                result = native::set_actor_property(2501,scenario::ActorProperty::TiltX,180);
                result = native::set_actor_property(2501,scenario::ActorProperty::DisableSecondaryMotion,1);
                result = native::select_camera(-2);";
            replace(1, camera, mirror)?;
        }
        // Reset the two villagers walking away after Lloyd's banishment.
        341 => {
            let pair = |a, b| {
                format!(
                    "native::configure_actor_animation({a},0,0,0,0); native::configure_actor_animation({b},0,0,0,0);"
                )
            };
            replace(1, &pair(23, 24), &pair(27, 28))?;
        }
        // Both conversation branches leave the expression stack empty.
        346 => replace(
            1,
            "vm::calculate(negate); vm::calculate(expression_end);",
            "",
        )?,
        // Despawn Presea's log before the castle reuses the same actor ID.
        377 => {
            let log = "native::create_scene_actor(210,28,3768,323+65,178+90,-1179648,0,0);";
            let detach = "vm::native(configure_actor_attachment);";
            replace(
                1,
                &format!("{detach} {log}"),
                &format!("{detach} native::despawn_actor(210); {log}"),
            )?;
        }
        // Defeating the enemy behind the bush must leave Sword Dancer alive.
        515 => {
            let enemy = |actor| {
                format!(
                    "native::spawn_enemy_actor({actor},123,46,1967,375,-9,315,1,8,8000,164,1,0,1,9999,0);"
                )
            };
            replace(1, &enemy(20), &enemy(21))?;
        }
        524 => {
            // At the widescreen cutoff use ring contact to track suspension.
            // Keep enemies visible even while movement is disabled.
            for value in [0, 1] {
                let read = |property| {
                    format!(
                        "result = native::get_actor_property(1065+memory::i32[0x082C],scenario::ActorProperty::{property}) == {value};"
                    )
                };
                replace(1, &read("HideModel"), &read("DisableRingContact"))?;
                replace(
                    1,
                    &format!(
                        "result = native::set_actor_property(1065+memory::i32[0x082C],scenario::ActorProperty::HideModel,{value});"
                    ),
                    "",
                )?;
            }
            // Award ten Soulfire per defeated group, charge elapsed time once,
            // and count every group toward the red floor exit.
            let groups =
                "native::field_system(fields::FieldSystemCommand::LastBattleFormationCount,0)";
            replace(
                1,
                "memory::i32[0x08C8]+=10;",
                &format!("memory::i32[0x08C8]+=10*{groups};"),
            )?;
            replace(
                1,
                "memory::i32[0x09C0]--;",
                &format!("memory::i32[0x09C0]-={groups};"),
            )?;
        }
        _ => (),
    }
    Ok(())
}
