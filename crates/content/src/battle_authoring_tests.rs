//! Editable battle defaults and model shadow membership.
use crate::{
    animation::Skeleton,
    battle_action::{ActionHit, ActionPose},
    library::{Snapshot, tests::Fixture},
};
use anyhow::{Result, ensure};
use serde_json::json;

use crate::check::geometry as glb;

#[test]
fn battle_authoring_names_and_defaults_keep_explicit_zero_and_independent_variants() -> Result<()> {
    let ordinary: ActionPose = serde_json::from_value(json!({"clip":"cast-opening"}))?;
    ensure!((ordinary.clip, ordinary.rate, ordinary.blend) == (13, 0.5, 4));
    let alternate: ActionPose = serde_json::from_value(
        json!({"clip":"slot-55","rate":0,"blend":0,"start":2,"repeat":true}),
    )?;
    ensure!(
        (
            alternate.clip,
            alternate.rate,
            alternate.blend,
            alternate.start,
            alternate.repeat
        ) == (55, 0., 0, 2., true)
    );
    let baseline: ActionHit =
        serde_json::from_value(json!({"kind":"slash","power":{"percent":90}}))?;
    let edited: ActionHit = serde_json::from_value(json!({
        "kind":"slash","power":{"percent":90},"guard_pressure":0,"hitstun":0,"cooldown":0,
        "stun_chance":0,"stagger":0,"recoil":0,"element":"neutral","overlimit_pause":false,
        "recoil_direction":"travel"
    }))?;
    use crate::battle_projectile::RecoilDirection::{AwayFromOwner, Travel};
    let fields = |hit: ActionHit| {
        (
            hit.guard_pressure,
            hit.hitstun,
            hit.cooldown,
            hit.stun_chance,
            hit.stagger,
            hit.recoil.0,
            hit.overlimit_pause,
            hit.recoil_direction,
        )
    };
    ensure!(fields(baseline) == (1, 20, 30, 1, 1, 1, true, AwayFromOwner));
    ensure!(fields(edited) == (0, 0, 0, 0, 0, 0, false, Travel));
    let restored = crate::check::round_trip(&edited)?;
    ensure!(restored == edited);
    ensure!(serde_json::to_value(restored)? == serde_json::to_value(edited)?);
    ensure!(serde_json::from_value::<ActionPose>(json!({"clip":13})).is_err());
    ensure!(serde_json::from_value::<ActionPose>(json!({"clip":"unmapped-role"})).is_err());
    Ok(())
}

#[test]
fn battle_authoring_shadow_properties_survive_joint_renames_and_mod_snapshots() -> Result<()> {
    let files = Fixture::new();
    let nodes = json!([
        {"name":"body","extras":{"resonance_bone":0}},
        {"name":"decoration","extras":{"resonance_bone":1,"shadow_bounds":false}},
        {"name":"hand-custom","extras":{"resonance_bone":2,"shadow_bounds":true}}
    ]);
    let flags = |snapshot: &mut Snapshot| -> Result<Vec<_>> {
        Ok(Skeleton::from_glb(&snapshot.read("body.glb", 65536)?)?
            .bones
            .into_iter()
            .map(|b| b.shadow_bounds)
            .collect())
    };
    let bytes = glb(nodes.clone())?;
    for layer in ["base", "shadow"] {
        files.put(layer, "body.glb", &bytes);
    }
    let library = files.open(&["shadow"])?;
    let mut retained = library.snapshot();
    let before = flags(&mut retained)?;
    let mut renamed = nodes;
    renamed[0]["name"] = "ns00".into();
    renamed[1]["name"] = "hips".into();
    files.write("shadow/body.glb", glb(renamed.clone())?);
    ensure!(before == [true, false, true]);
    ensure!(flags(&mut library.snapshot())? == before);

    renamed[1]["extras"]["shadow_bounds"] = true.into();
    files.write("shadow/body.glb", glb(renamed.clone())?);
    ensure!(flags(&mut library.snapshot())? == [true, true, true]);
    ensure!(flags(&mut retained)? == before);
    renamed[1]["extras"]["shadow_bounds"] = "false".into();
    ensure!(Skeleton::from_glb(&glb(renamed)?).is_err());
    Ok(())
}
