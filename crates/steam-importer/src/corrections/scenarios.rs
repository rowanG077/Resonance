//! Correct the shared scenario once, before writing the field's editable source.
use anyhow::{Context, Result, ensure};
use std::fmt::Write;

pub(crate) fn correct(id: u16, text: &mut String) -> Result<()> {
    let edit: fn(&mut [String]) -> Result<()> = match id {
        // Mirror the right Renegade (2501) to match the left guard's pose. Scaling
        // all three axes by -100% flips the model. The half-turn around X cancels
        // the Y and Z flips, leaving only the left-right reflection.
        // Disable secondary motion to keep the pose symmetric and use heading 280
        // both at spawn and whenever the scene turns the guard back into position.
        143 => mirror_guard,
        // This field has no local camera track. Leave its camera under the
        // control of the region handlers when the player enters.
        94 => |lines| {
            let entry = task(lines, "entry")?;
            let start = entry
                .iter()
                .position(|line| line.contains("::play_camera_track("))
                .context("missing camera track")?;
            let end = entry[start..]
                .iter()
                .position(|line| line.trim_end().ends_with(';'))
                .context("unterminated camera call")?;
            entry[start..=start + end].fill(String::new());
            Ok(())
        },
        // Sword Dancer already uses actor 20. Give the enemy behind the bush its
        // own ID so defeating it doesn't also remove Sword Dancer.
        515 => |lines| {
            let scene = task(lines, "sub_1054")?;
            let actor = last_actor_call(scene, "spawn_enemy_actor", 20)? + 1;
            scene[actor] = scene[actor].replace("20", "21");
            Ok(())
        },
        // After Lloyd's banishment, villagers 27 and 28 walk away. Reset their
        // reaction animations so they can walk normally. Resetting 23 and 24
        // leaves the departing pair sliding across the ground in a fixed pose.
        341 => |lines| {
            let scene = task(lines, "sub_2CC8")?;
            for (old, new) in [(23, 27), (24, 28)] {
                let actor = last_actor_call(scene, "configure_actor_animation", old)? + 1;
                scene[actor] = scene[actor].replace(&old.to_string(), &new.to_string());
            }
            Ok(())
        },
        // Both branches of this villager's conversation leave the expression stack
        // empty. Remove the stray negation and its terminator so the script can
        // restore player input without trying to pop a missing operand.
        346 => |lines| {
            let conversation = task(lines, "actor_202")?;
            let i = conversation
                .windows(2)
                .position(|pair| {
                    pair[0].contains("(negate)") && pair[1].contains("(expression_end)")
                })
                .context("missing stray negation")?;
            conversation[i..i + 2].fill(String::new());
            Ok(())
        },
        // The six passengers sink into the deck as the boat leaves Izoold.
        // Negative Y points up on the boat's attachment point, so moving from
        // -45 to -48 raises their feet and shadows three units. Use the same
        // offset when the boat arrives in Palmacosta (0055).
        55 | 354 => passengers,
        // Removing Presea at the castle leaves the log she carried in the scene.
        // Despawn it before the script reuses actor 210 for the log on the ground
        // so later interactions target a single log.
        377 => |lines| {
            let scene = task(lines, "sub_0FA5")?;
            let i = last_actor_call(scene, "create_scene_actor", 210)?;
            let actor = scene[i + 1].trim().trim_end_matches(',');
            let despawn = format!("    native::despawn_actor({actor});\n");
            scene[i].insert_str(0, &despawn);
            Ok(())
        },
        // On widescreen, enemies can still be in view at the 1400-unit cutoff.
        // The script already toggles DisableRingContact when it suspends and
        // resumes enemies. Use that flag to track inactivity so the models stay
        // visible while their movement and collisions are suspended.
        //
        // A combined encounter returns one victory for several enemy groups.
        // Award 10 Soulfire (0x08C8) per group and charge elapsed time once.
        // On red floors, subtract every defeated group from the remaining count
        // (0x09C0) or the exit can stay locked after the last enemy falls.
        524 => niflheim,
        // Shadow's fragments can fall behind or drift off the map while the
        // player pushes blocks. Anchor collected fragments to the player in both
        // temple rooms (0126 and 0127). The script uses behavior 12 (ChasePlayer)
        // to recognize followers, so update those checks too or the same fragment
        // can trigger its pickup again.
        126 => |lines| anchor_fragments(lines, 11, 6),
        127 => |lines| anchor_fragments(lines, 15, 11),
        _ => return Ok(()),
    };
    let mut lines: Vec<_> = text.split_inclusive('\n').map(str::to_owned).collect();
    edit(&mut lines)?;
    *text = lines.concat();
    Ok(())
}

fn task<'a>(lines: &'a mut [String], name: &str) -> Result<&'a mut [String]> {
    let header = format!("pub task {name}(");
    let start = lines
        .iter()
        .position(|line| line.starts_with(&header))
        .with_context(|| format!("missing task {name}"))?;
    let body = &mut lines[start + 1..];
    let end = body
        .iter()
        .position(|line| line.starts_with('}'))
        .with_context(|| format!("unterminated task {name}"))?;
    Ok(&mut body[..end])
}

// The earlier animation for villager 23 and the first creation of Presea's
// log are both intentional. Find the final call with this actor argument.
fn last_actor_call(lines: &[String], operation: &str, actor: u32) -> Result<usize> {
    let function = format!("::{operation}(");
    let argument = format!("actor_id: {actor},");
    lines
        .windows(2)
        .rposition(|pair| pair[0].trim_end().ends_with(&function) && pair[1].trim() == argument)
        .with_context(|| format!("missing {operation} for actor {actor}"))
}

fn mirror_guard(lines: &mut [String]) -> Result<()> {
    let scene = task(lines, "sub_09BF")?;
    let camera = scene
        .iter()
        .position(|line| line.contains("::select_camera("))
        .context("missing guard scene camera")?;
    // This actor ID is reused later in the same scene.
    let spawn = last_actor_call(&scene[..camera], "spawn_actor", 2501)?;
    let actor = scene[spawn + 1].trim().to_owned();
    let yaw = scene[spawn..camera]
        .iter_mut()
        .take_while(|line| !line.trim_end().ends_with(';'))
        .find(|line| line.contains("yaw: 260,"))
        .context("missing initial guard heading")?;
    *yaw = yaw.replace("260", "280");
    for operation in ["set_actor_orientation", "set_actor_heading"] {
        let call = format!("::{operation}({actor}");
        let turn = scene
            .iter_mut()
            .find(|line| line.contains(&call) && line.contains("value: 260)"))
            .with_context(|| format!("missing guard {operation}"))?;
        *turn = turn.replace("260", "280");
    }

    let setter = scene[..spawn]
        .iter()
        .find(|line| line.trim_end().ends_with("::set_actor_property("))
        .context("missing actor property setter")?
        .trim_end();
    let mut pose = String::new();
    for (property, value) in [
        ("ScaleX", -100),
        ("ScaleY", -100),
        ("ScaleZ", -100),
        ("TiltX", 180),
        ("DisableSecondaryMotion", 1),
    ] {
        let arg = format!("property: scenario::ActorProperty::{property},");
        if property == "DisableSecondaryMotion" {
            writeln!(
                pose,
                "{setter}\n        {actor}\n        {arg}\n        value: {value}\n    );"
            )?;
        } else {
            writeln!(pose, "{setter}{actor} {arg} value: {value});")?;
        }
    }
    scene[camera].insert_str(0, &pose);
    Ok(())
}

fn passengers(lines: &mut [String]) -> Result<()> {
    let mut moved = 0;
    for line in lines {
        if line.contains("::set_actor_position(")
            && line.contains("::CharacterId::")
            && line.contains("y: -45,")
        {
            *line = line.replace("y: -45,", "y: -48,");
            moved += 1;
        }
    }
    ensure!(moved == 6, "expected six boat passengers");
    Ok(())
}

fn anchor_fragments(lines: &mut [String], tests: usize, assignments: usize) -> Result<()> {
    let mut checked = 0;
    let mut set = 0;
    for line in lines {
        if line.contains("::Behavior) != 12") {
            *line = line.replace("!= 12", "!= scenario::ActorBehavior::AnchoredToPlayer");
            checked += 1;
        } else if line.contains("::ActorBehavior::ChasePlayer") {
            *line = line.replace("ChasePlayer", "AnchoredToPlayer");
            set += 1;
        }
    }
    ensure!(
        (checked, set) == (tests, assignments),
        "unexpected fragment behaviors"
    );
    Ok(())
}

fn niflheim(lines: &mut [String]) -> Result<()> {
    let scene = task(lines, "sub_3E4C")?;
    let mut changes = 0;
    for i in 0..scene.len() {
        if scene[i].contains("::HideModel)") {
            let block = scene
                .get_mut(i..i + 6)
                .context("incomplete visibility change")?;
            ensure!(
                block[1].contains("::set_actor_property(")
                    && block[3].contains("::HideModel,")
                    && block[5].trim() == ");",
                "unexpected visibility change"
            );
            block[0] = block[0].replace("HideModel", "DisableRingContact");
            block[1..].fill(String::new());
            changes += 1;
        }
    }
    ensure!(changes == 2, "expected enemy suspension and resumption");

    let victory = task(lines, "actor_200")?;
    let count = "native::field_system(command: fields::FieldSystemCommand::LastBattleFormationCount, argument: 0)";
    let reward = victory
        .iter_mut()
        .find(|line| line.contains("[0x08C8] += 10;"))
        .context("missing Soulfire reward")?;
    *reward = reward.replace("10;", &format!("10 * {count};"));
    let remaining = victory
        .iter_mut()
        .find(|line| line.contains("[0x09C0]--"))
        .context("missing red-floor enemy counter")?;
    *remaining = remaining.replace("--", &format!(" -= {count}"));
    Ok(())
}
