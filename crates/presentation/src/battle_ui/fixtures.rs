//! Condition priorities and prepared HUD rendering.
use super::*;

pub(super) use crate::test_support::asset_root;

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
    let dialogue: DialogueArt = view.json(
        "ui/dialogue.jsonc",
        resonance_content::preparation::JSON_LIMIT,
    )?;
    let font: BitmapFont = view.json(&dialogue.font, resonance_content::preparation::JSON_LIMIT)?;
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

pub(super) fn actor() -> resonance_battle::ActorFrame {
    let mut actor = crate::test_support::actor(Side::Party, 800, 100);
    actor.tp = 7;
    actor.conditions = Default::default();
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

pub(super) fn frame(party: usize, enemies: usize) -> BattleFrame {
    let mut actors = vec![actor(); party + enemies];
    for enemy in &mut actors[party..] {
        enemy.side = Side::Enemy;
    }
    BattleFrame {
        update: 99,
        targets: vec![None; actors.len()],
        actors,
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

/// Reuse one bitmap cell for tests that only depend on glyph dimensions.
pub(super) fn font(text: &str, side: u32, width: u32, height: u32) -> BitmapFont {
    let glyph = resonance_content::font::Glyph {
        rect: [0, 0, width, height],
        advance: width,
    };
    BitmapFont {
        texture: String::new(),
        width: side,
        height: side,
        line_height: height,
        glyphs: text.chars().map(|ch| (ch, glyph.clone())).collect(),
    }
}

impl Artwork {
    pub(super) fn advance_ticks(
        &mut self,
        frame: &BattleFrame,
        ticks: u32,
        paused: bool,
    ) -> Result<()> {
        for _ in 0..ticks {
            self.advance(frame, paused)?;
        }
        Ok(())
    }

    pub(super) fn prepare_world(&mut self) -> World {
        let mut world = World::new();
        self.prepare(&mut world.commands(), crate::Resolution::default());
        world.flush();
        world
    }
}

impl HudLayer {
    #[track_caller]
    pub(super) fn batch(&self) -> &Batch {
        &self
            .rendered
            .as_ref()
            .expect("unprepared HUD layer")
            .uploaded
            .as_ref()
            .expect("no batch uploaded")
            .0
    }

    pub(super) fn depth(&self, world: &World) -> f32 {
        world
            .get::<GlobalTransform>(self.rendered.as_ref().unwrap().entity)
            .unwrap()
            .translation()
            .z
    }
}

pub(super) fn blank(batches: &[Batch]) -> bool {
    batches.iter().all(|b| b.is_empty())
}

#[track_caller]
pub(super) fn assert_bounds(batches: &[Batch], [left, bottom, right, top]: [f32; 4]) {
    for (layer, batch) in batches.iter().enumerate() {
        for &[x, y, _] in &batch.positions {
            assert!(
                (left..=right).contains(&x) && (bottom..=top).contains(&y),
                "layer {layer} vertex ({x}, {y}) outside [{left}, {bottom}] to [{right}, {top}]"
            );
        }
    }
}
