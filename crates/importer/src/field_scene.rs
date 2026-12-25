//! Field controller recipes shared by the Steam scene and model passes.
use anyhow::{Result, ensure};
use serde_json::{Value, json};

/// Attach the shared exit approach and swing to an indexed scenery hinge.
pub fn annotate_door(node: &mut Value) -> Result<()> {
    if node.get("mesh").is_some() || node["extras"]["resonance_bone"].is_null() {
        return Ok(());
    }
    let Some(name) = node["name"].as_str() else {
        return Ok(());
    };
    if !name.starts_with("DOOR") || !name.contains("_AUTO") {
        return Ok(());
    }
    let (name, suffix) = name.rsplit_once('-').unwrap_or((name, ""));
    let name = if suffix.parse::<u16>().is_ok_and(|n| n >= 2)
        && name
            .split_once("_W")
            .is_some_and(|(_, width)| !width.is_empty())
    {
        name
    } else {
        node["name"].as_str().unwrap()
    };
    let width = name.split_once("_W").map_or(Ok(200.), |(_, value)| {
        value
            .split('_')
            .next()
            .unwrap()
            .replace('e', ".")
            .parse::<f32>()
    })?;
    ensure!(
        width.is_finite() && width.abs() <= 2000.,
        "invalid door width"
    );
    let pull = name.contains("_PULL");
    ensure!(
        pull != name.contains("_PUSH"),
        "door lacks push/pull direction"
    );
    let distance = if pull && width < 0. {
        -45.287_f32
    } else {
        -55.287_f32
    };
    let angle = if name.contains("_AUTO_L") { 45. } else { 30. }
        * if pull { 1. } else { -1. }
        * if width < 0. { -1. } else { 1. };
    node["extras"]["door_approach"] = json!([-0.7 * width, distance, 0.]);
    node["extras"]["door_action"] = json!(if pull { "pull" } else { "push" });
    node["extras"]["door_angle_degrees"] = json!(angle);
    Ok(())
}

/// These resources receive images from their native effect callers. The GPL
/// stores geometry; its texture input is supplied by the caller's draw contract.
pub fn caller_textured_model(id: u32, section: usize) -> bool {
    section == 16 && matches!(id, 125 | 499)
}

pub fn global_overlay_path(id: u32) -> Option<&'static str> {
    match id {
        38 => Some("ui/location-titles/iselia-japanese.jsonc"),
        49 => Some("ui/ending/party-with-kratos.jsonc"),
        50 => Some("ui/ending/party-with-zelos.jsonc"),
        51 => Some("ui/ending/fin.jsonc"),
        68611 => Some("effects/overlays/radial-burst.jsonc"),
        68614 => Some("effects/overlays/ornate-ring.jsonc"),
        _ => None,
    }
}
