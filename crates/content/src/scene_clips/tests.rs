use crate::SceneClip;
use anyhow::Result;
use serde_json::json;
use std::sync::Arc;

#[test]
fn compact_bindings_preserve_requests_autoplay_and_first_slot_priority_in_every_order() -> Result<()>
{
    let mut clips = Vec::new();
    for bank in [None, Some(7), Some(8)] {
        for (resource_slot, local) in [(0, true), (12, false)] {
            let motion = if local == bank.is_none() {
                "a.glb"
            } else {
                "b.glb"
            };
            clips.push(SceneClip {
                motion: motion.into(),
                resource_slot,
                animation_resource: bank,
                ..Default::default()
            });
        }
    }
    fn permutations(clips: &mut [SceneClip], at: usize) -> Result<usize> {
        if at == clips.len() {
            // Ordered equality checks the complete bank/slot map, first clip
            // (autoplay) and priority of every matching slot at the same time.
            let wire = json!(clips);
            let decoded = SceneClip::bindings(wire.clone())?;
            assert_eq!(clips, decoded);
            assert_eq!(wire, json!(decoded));
            return Ok(1);
        }
        let mut count = 0;
        for i in at..clips.len() {
            clips.swap(at, i);
            count += permutations(clips, at + 1)?;
            clips.swap(at, i);
        }
        Ok(count)
    }
    assert_eq!(permutations(&mut clips, 0)?, 720);
    Ok(())
}

#[test]
fn shared_clip_edits_reach_exact_slots_and_banks_and_keep_distinct_pose_chains() -> Result<()> {
    let mut value = json!([
        {"motion":"idle.glb","resource_slot":12},
        {"motion":"idle.glb","resource_slot":36},
        {"motion":"greeting.glb","resource_slot":12,"animation_resource":1},
        {"motion":"greeting.glb","resource_slot":12,"animation_resource":2},
        {"motion":"different.glb","resource_slot":16,"animation_resource":2},
        {"motion":"greeting.glb","resource_slot":12,"animation_resource":3,
         "pose_chains":["hair"],"joints":{"hips":"waist","cape":null}}
    ]);
    let mut expected = SceneClip::bindings(value.clone())?;
    assert_eq!(json!(expected), value);
    for row in &mut value.as_array_mut().unwrap()[2..4] {
        row["motion"] = "modded.glb".into();
    }
    for clip in &mut expected {
        if matches!(clip.animation_resource, Some(1 | 2)) && clip.resource_slot == 12 {
            clip.motion = "modded.glb".into();
        }
    }
    // All unselected targets, joint overrides and pose chains must survive.
    assert_eq!(SceneClip::bindings(value)?, expected);
    Ok(())
}

#[test]
fn bindings_reject_missing_duplicate_and_old_request_shapes() {
    let local = json!({"motion":"a.glb","resource_slot":12});
    let shared = json!({"motion":"a.glb","resource_slot":12,"animation_resource":1});
    for rows in [
        json!([{"motion":"a.glb"}]),
        json!([local, local]),
        json!([shared, shared]),
        json!([local,{"motion":"b.glb","resource_slot":12}]),
        json!([{"motion":"a.glb","slots":[12]}]),
        json!([{"motion":"a.glb","resource_slot":12,"banks":[1]}]),
        json!([{"motion":"../outside.glb","resource_slot":12}]),
    ] {
        assert!(
            SceneClip::bindings(rows.clone()).is_err(),
            "accepted {rows}"
        );
    }
}

#[test]
fn aliases_share_joint_maps_and_edits_only_change_the_selected_binding() -> Result<()> {
    let aliases = [(1, 12), (1, 36), (2, 12), (2, 36)].map(|(bank, slot)| {
        json!({
            "motion":"idle.glb", "resource_slot":slot, "animation_resource":bank,
            "joints":{"hips":"waist","cape":null}
        })
    });
    let mut clips = SceneClip::bindings(json!(aliases))?;
    let first = &clips[0].joints;
    assert!(clips.iter().all(|clip| Arc::ptr_eq(&clip.joints, first)));
    Arc::make_mut(&mut clips[0].joints).insert("hips".into(), Some("new-waist".into()));
    crate::observe!("joint aliases across clip slots";
        clips[0].joints["hips"].as_deref() => Some("new-waist");
        clips[1..].iter().all(|clip| clip.joints["hips"].as_deref() == Some("waist"));
    );
    assert_eq!(SceneClip::bindings(json!(clips))?, clips);
    Ok(())
}
