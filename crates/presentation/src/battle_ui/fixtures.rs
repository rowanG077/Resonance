//! Condition priorities and prepared HUD rendering.
use super::*;
use crate::test_support::installed_library;
use crate::test_support::prelude::*;
use resonance_content::{
    battle_ui::document, menu_data, preparation, prepared::Files, session::SessionData,
};

pub(super) use crate::test_support::asset_root;

pub(super) fn party_keys(
    artwork: &Artwork,
    roles: &[Character],
) -> Result<Vec<resonance_content::characters::Key>> {
    let namespace = &artwork.session.namespace;
    roles
        .iter()
        .map(|role| namespace.native_key::<resonance_content::characters::Entry>(*role as u32))
        .collect()
}

pub(super) fn dialogue_font() -> Result<BitmapFont> {
    let mut view = installed_library()?.snapshot();
    let dialogue: DialogueArt = view.json("ui/dialogue.jsonc", preparation::JSON_LIMIT)?;
    let font: BitmapFont = view.json(&dialogue.font, preparation::JSON_LIMIT)?;
    font.validate()?;
    Ok(font)
}

pub(super) fn battle_art() -> Result<Art> {
    let mut snapshot = installed_library()?.prepare(Diagnostics::new(true), &|| false);
    document::capture(&mut snapshot)
}

pub(super) fn battle_font() -> Result<BitmapFont> {
    let art = battle_art()?;
    art.font.validate()?;
    Ok(art.font)
}

pub(super) fn strip_state() -> resonance_game::battle::command::Frame {
    let owner = crate::battle::fixtures::actor_id(0);
    let mut command = resonance_game::battle::command::Frame::strip(
        owner,
        resonance_battle::ControllerPort::One,
        u8::MAX,
    );
    command.connected[0] = true;
    command
}

pub(super) fn tech_target(actor: ActorId) -> resonance_game::battle::command::View {
    use resonance_game::battle::command::{TechTarget, View};
    View::TechTarget(TechTarget {
        actor,
        issuer: actor,
        technique: resonance_battle::TechniqueId(1),
        selected: None,
    })
}

pub(super) fn actor() -> resonance_battle::ActorFrame {
    let mut actor = crate::test_support::actor(Side::Party, 800, 100);
    actor.tp = 7;
    actor.conditions = Default::default();
    actor.position = [100., 4., 20.];
    actor.heading = 90.;
    actor.facing_direction = [1., 0., 0.];
    actor.body.center_offset = [0., 50., 0.];
    resonance_game::battle::event_models::idle_actor(actor)
}

pub(super) fn frame(party: usize, enemies: usize) -> BattleFrame {
    let mut actors = vec![actor(); party + enemies];
    for enemy in &mut actors[party..] {
        enemy.side = Side::Enemy;
    }
    BattleFrame {
        update: 99,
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

pub(super) fn blank(batches: &[Batch]) -> bool {
    batches.iter().all(|b| b.is_empty())
}

#[track_caller]
pub(super) fn assert_bounds<'a>(
    batches: impl IntoIterator<Item = &'a Batch>,
    [left, bottom, right, top]: [f32; 4],
) {
    for (layer, batch) in batches.into_iter().enumerate() {
        for [x, y, _] in batch.iter().flat_map(|q| q.positions) {
            assert!(
                (left..=right).contains(&x) && (bottom..=top).contains(&y),
                "layer {layer} vertex ({x}, {y}) outside [{left}, {bottom}] to [{right}, {top}]"
            );
        }
    }
}

pub(super) fn test_artwork() -> Result<(Artwork, App)> {
    test_artwork_with(document::PATH, |_| {}, &Diagnostics::new(true))
}

pub(super) fn test_artwork_with(
    document_path: &str,
    edit: impl FnOnce(&mut serde_json::Value),
    diagnostics: &Diagnostics,
) -> Result<(Artwork, App)> {
    let root = asset_root();
    let mut snapshot = installed_library()?.prepare(diagnostics.clone(), &|| false);
    let mut document: serde_json::Value = snapshot.json(document_path, preparation::JSON_LIMIT)?;
    edit(&mut document);
    preparation::gameplay(&mut snapshot)?;
    preparation::ui(&mut snapshot)?;
    let art = document::read(
        &mut |path| {
            if path == document_path {
                return Ok(serde_json::to_vec(&document)?.into());
            }
            snapshot.read(path, preparation::ASSET_LIMIT)
        },
        diagnostics,
    )?;
    snapshot.read(&art.font.texture, preparation::ASSET_LIMIT)?;
    let files = Files::from_snapshot(snapshot)?;
    let session = std::sync::Arc::new(SessionData::load(&files)?);
    let mut app = crate::test_support::image_app(&root);
    let server = app.read_resource::<AssetServer>().clone();
    let mut artwork = Artwork::load(
        art,
        session,
        |path| {
            (![
                document::PATH,
                menu_data::GRADE_SHOP_PATH,
                menu_data::CRAFTING_PATH,
                menu_data::WORLD_MAP_PATH,
                menu_data::PRESENTATION_PATH,
                menu_data::MONSTER_BOOK_PATH,
            ]
            .contains(&path)
                && !path.ends_with("/character.jsonc")
                && !path.ends_with("/item.jsonc"))
            .require("HUD reread a prepared descriptor")?;
            Ok(files.read(path)?.to_vec())
        },
        &[],
        false,
        &server,
        &mut app.edit_resource::<Assets<Image>>(),
        diagnostics,
        &Resident::default(),
    )?;
    crate::test_support::until(10, 1, "test HUD images did not load", || {
        app.update();
        Ok(artwork
            .images_ready(
                &server,
                &mut app.edit_resource::<Assets<Image>>(),
                diagnostics,
            )?
            .then_some(()))
    })?;
    Ok((artwork, app))
}
