//! Condition priorities and prepared HUD rendering.
use super::*;
use resonance_battle::conditions::{Conditions, Layers};

pub(super) fn asset_root() -> std::path::PathBuf {
    std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
        Into::into,
    )
}

pub(super) fn party_keys(
    artwork: &Artwork,
    roles: &[Character],
) -> Result<Vec<resonance_content::characters::Key>> {
    let namespace = artwork
        .session
        .namespace
        .as_ref()
        .context("missing HUD fixture namespace")?;
    roles
        .iter()
        .map(|role| namespace.native_key::<resonance_content::characters::Entry>(*role as u32))
        .collect()
}

pub(super) fn dialogue_font() -> Result<BitmapFont> {
    let root = asset_root();
    let mut view = resonance_content::library::Library::open_paths(&root, &[])?.snapshot();
    let dialogue: DialogueArt = serde_json::from_slice(&view.read(
        "ui/dialogue.jsonc",
        resonance_content::preparation::JSON_LIMIT,
    )?)?;
    let font: BitmapFont = serde_json::from_slice(&std::fs::read(root.join(dialogue.font))?)?;
    font.validate()?;
    Ok(font)
}

pub(super) fn battle_art() -> Result<Art> {
    let mut snapshot = resonance_content::library::Library::open(&asset_root(), &[])?.snapshot();
    resonance_content::battle_ui::document::capture(
        &mut snapshot,
        &resonance_content::diagnostics::Diagnostics::new(true),
        &|| false,
    )
}

pub(super) fn battle_font() -> Result<BitmapFont> {
    let art = battle_art()?;
    art.font.validate()?;
    Ok(art.font)
}

pub(super) fn actor(layers: Layers) -> resonance_battle::ActorFrame {
    let mut actor = crate::test_support::actor(Side::Party, 800, 100);
    actor.tp = 7;
    actor.conditions = Conditions::new(layers);
    actor.position = [100., 4., 20.];
    actor.heading = 90.;
    actor.facing_direction = [1., 0., 0.];
    actor.body.center_offset = [0., 50., 0.];
    resonance_battle::ActorFrame {
        effect_center: actor.effect_origin(),
        state: actor,
        activity: Activity::Idle,
        paralysis_recoil: false,
        normal_landing_attack: false,
        cast_releasing: false,
        cast_target: None,
        stun_remaining: 0,
        stun_struggling: false,
    }
}

pub(super) fn frame(actor: resonance_battle::ActorFrame) -> BattleFrame {
    BattleFrame {
        update: 99,
        targets: vec![None],
        actors: vec![actor],
        camera: Some(resonance_battle::CameraPose {
            eye: [0., 100., 500.],
            focus: [0.; 3],
            pitch: 0.,
            yaw: 0.,
            radius: 500.,
        }),
        ..Default::default()
    }
}
