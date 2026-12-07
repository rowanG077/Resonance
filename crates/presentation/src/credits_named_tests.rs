use super::*;
use crate::test_support::{Overlay, capture, observe};
use resonance_content::{
    credits::document, diagnostics::Diagnostics, game_over, library::Library, prepared::Files,
};
use resonance_game::{game_over::Assets as GameOver, screen_resources::capture_program};
use serde_json::json;

const SCENARIO: &str = "fields/ending/scenario.sym";
const TEAM: &str = "ui/credits/team.ktx2";
const MUSIC: &str = "audio/music/credits.flac";
const FONT: &str = "fonts/dialogue/font.jsonc";
const END: &str = game_over::document::PATH;
const BACKGROUND: &str = "ui/game-over/background.ktx2";

fn wave(rate: u32, frames: u32) -> Result<Vec<u8>> {
    resonance_formats::flac::encode(2, rate, &[2000, -1000].repeat(frames as usize), None)
}
fn picture(width: u32, height: u32) -> Result<Vec<u8>> {
    Ok(resonance_formats::ktx2::encode_rgba8(
        width,
        height,
        &vec![255; (width * height * 4) as usize],
    )?)
}
fn script(command: &str) -> String {
    format!(
        "script scenario; use std::scenario;
        events {{ entry entry; }}
        task entry() {{ native::configure_session(scenario::SessionCommand::{command}, 0); end; }}"
    )
}

fn fixture() -> Result<Overlay> {
    let root = Overlay::base()?;
    resonance_importer::cook_scripts(&root.path())?;
    let characters: String = (32u8..=126).map(char::from).collect();
    root.save(
        FONT,
        json!({"texture":"fonts/dialogue.ktx2",
        "width":1,"height":1,"line_height":1,
        "glyphs":[{"characters":characters,"rect":[0,0,1,1],"advance":1}]}),
    )?;
    root.write("fonts/dialogue.ktx2", picture(1, 1)?)?;
    let texture = json!({"image":"ui/unused.ktx2","size":[16,16]});
    root.save("ui/dialogue.jsonc",
        json!({"font":FONT,
        "textures":vec![texture.clone();9],"cursor":texture,
        "selection":{"mode":0,"color":[255,255,255,255],"row_offsets":vec![0;9],"bob_amplitude":0,"bob_step":0}}),
    )?;
    root.save(
        END,
        json!({
        "background":{"image":BACKGROUND,"size":[640,480]},
        "font":FONT,"caption":"Try again", "choices":["Load","Quit"]}),
    )?;
    root.write(BACKGROUND, picture(640, 480)?)?;
    root.save(
        document::PATH,
        json!({
        "style":{"glyph_size":[16,16],"color":[255,255,255,255],"line_height":20,"tab_width":32},
        "scroll":{"height_pixels":1000,"speed_divisor_ticks":100,"stop_margin_pixels":100},
        "blocks":[{"lines":["Credits"],"align":"left"},{"image":TEAM,"size":[16,16]}],
        "music":{"path":MUSIC},"final_hold_ticks":180}),
    )?;
    root.write(TEAM, picture(16, 16)?)?;
    root.write(MUSIC, wave(32000, 320)?)?;
    root.write(SCENARIO, script("Credits"))?;
    Ok(root)
}
fn prepare(library: &Library, diagnostics: Diagnostics) -> Result<Files> {
    let mut snapshot = library.snapshot();
    capture_program(&mut snapshot, SCENARIO, &diagnostics, &|| false)?;
    Files::from_snapshot(snapshot, || false, diagnostics)
}
#[test]
fn named_screens_capture_mod_text_art_and_current_recording_clocks() -> Result<()> {
    let root = fixture()?;
    let base = root.library()?;
    let first = prepare(&base, Diagnostics::new(true))?;
    let original = Manifest::load(&first)?;
    observe!("initial playback";
        (original.music.frames,original.music.sample_rate) => (320,32000);
        GameOver::from_prepared(first.clone())?.art.caption => "Try again";
    );
    let modification = Overlay::empty()?;
    modification.write(MUSIC, wave(16000, 1600)?)?;
    modification.write(TEAM, picture(24, 24)?)?;

    let mut credit_text = root.read::<serde_json::Value>(document::PATH)?;
    credit_text["blocks"][0] = json!({"lines":["Edited credits", "Mod author"],"line_spacing":36});
    modification.save(document::PATH, credit_text)?;
    let mut game_over = root.read::<serde_json::Value>(END)?;
    game_over["caption"] = "A different ending".into();
    game_over["choices"] = json!(["Resume", "Return"]);
    modification.save(END, game_over)?;
    let modified = root.modded("ending", &modification)?;
    let second = prepare(&modified, Diagnostics::new(true))?;
    let changed = Manifest::load(&second)?;
    let game_over = GameOver::from_prepared(second.clone())?;
    let texture = resonance_formats::texture::ktx2;
    observe!("translated screens";
        (changed.music.frames, changed.music.sample_rate) => (1600, 16000);
        texture(&*second.read(TEAM)?)? => texture(&picture(24, 24)?)?;
        game_over.art.caption => "A different ending";
        game_over.art.choices => ["Resume", "Return"];
        &*first.read(TEAM)? => picture(16, 16)?;
    );
    for picture in [&original.pictures[0], &changed.pictures[0]] {
        assert_eq!([picture.width, picture.height], [16, 16]);
    }
    assert!(changed.roll.lines().any(|text| text == "Mod author"));
    let font: BitmapFont = second.json(FONT)?;
    let batches = layout(&changed, &font, &Default::default())?;
    assert_eq!(batches[2][0].positions[0][1], 240. - 56.);
    let frames =
        |manifest, files| -> Result<_> { Ok(Audio::prepare(manifest, files)?.decoder().count()) };
    let credit_edit = |path: &str| path == document::PATH || path.ends_with("credits.flac");
    let restored = Manifest::load(&prepare(&base, Diagnostics::new(true))?)?;
    observe!("credit override";
        second.overrides().iter().any(|change| credit_edit(&change.path));
        frames(&changed,&second)? > frames(&original,&first)?*9, "replacement duration did not affect actual playback";
        restored.music.frames => 320;
    );
    Ok(())
}

#[test]
fn reentry_rechecks_screen_dependencies_with_the_edited_program() -> Result<()> {
    let root = fixture()?;
    let library = root.library()?;
    let load = |reuse: Option<Arc<Files>>| {
        capture(&library, |snapshot, diagnostics| {
            if let Some(files) = reuse {
                snapshot.reuse(files)?;
            }
            capture_program(snapshot, SCENARIO, diagnostics, &|| false)
        })
    };
    let (files, original) = load(None)?;
    assert!(Manifest::captured(&files));
    let files = Arc::new(files);
    root.write(SCENARIO, script("ReturnToTitle"))?;
    let (changed, replacement) = load(Some(files.clone()))?;
    assert!(!Manifest::captured(&changed));
    let entry = |program: &symphonia_script::Program| program.instruction(program.entry());
    assert_ne!(entry(&replacement), entry(&original));
    root.write(SCENARIO, b"invalid scenario source")?;
    assert!(load(Some(files)).is_err());
    Ok(())
}

#[test]
fn screen_discovery_follows_edited_branches_and_retains_dynamic_choices() -> Result<()> {
    let root = fixture()?;
    let path = SCENARIO;
    root.write(path, script("ReturnToTitle"))?;
    fs::remove_file(root.path().join(document::PATH))?;
    let library = root.library()?;
    assert!(!Manifest::captured(&prepare(
        &library,
        Diagnostics::new(true)
    )?));
    // Even a currently unselected branch must prepare its valid screen choice.
    let branch = script("Credits").replace("native::", "if (1) { end; } native::");
    let dynamic =
        script("Credits").replace("scenario::SessionCommand::Credits", "memory::i32[0x800]");
    for contents in [dynamic, branch] {
        root.write(path, contents)?;
        let error = prepare(&library, Diagnostics::new(false))
            .err()
            .context("missing credits were ignored")?;
        let text = format!("{error:#}");
        assert!(
            text.contains(document::PATH) && text.contains(path),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn screen_capture_rejects_invalid_media_and_preserves_optional_background_policy() -> Result<()> {
    let root = fixture()?;
    let library = root.library()?;
    let first = prepare(&library, Diagnostics::new(true))?;
    for (path, broken, original, expected) in [
        (MUSIC, "invalid FLAC", wave(32000, 320)?, "credits.flac"),
        (TEAM, "broken KTX2", picture(16, 16)?, "team.ktx2"),
    ] {
        root.write(path, broken)?;
        let error = prepare(&library, Diagnostics::new(true))
            .err()
            .with_context(|| format!("{broken} accepted at {path}"))?;
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        assert_eq!(Manifest::load(&first)?.music.frames, 320);
        root.write(path, original)?;
    }
    fs::remove_file(root.path().join(BACKGROUND))?;
    assert!(prepare(&library, Diagnostics::new(true)).is_err());
    let diagnostics = Diagnostics::new(false);
    let tolerant = prepare(&library, diagnostics.clone())?;
    assert_eq!(diagnostics.entries()[0].scope, "game-over background");
    assert!(GameOver::from_prepared(tolerant).is_ok());
    let calls = std::cell::Cell::new(0);
    assert!(
        capture_program(
            &mut library.snapshot(),
            SCENARIO,
            &Diagnostics::new(false),
            &|| {
                calls.set(calls.get() + 1);
                calls.get() > 3
            }
        )
        .is_err()
    );
    Ok(())
}

#[test]
#[ignore = "requires a complete current named library; prepares the original ending route without devices"]
fn original_ending_route_captures_credits_and_game_over_content() -> Result<()> {
    let install = crate::test_support::Install::new()?;
    let (files, _) = capture(&install.base, |snapshot, diagnostics| {
        let entry = snapshot.field(534)?;
        let ending: resonance_content::field::document::Definition =
            snapshot.json(&entry, 1024 * 1024)?;
        capture_program(snapshot, &ending.script, diagnostics, &|| false)
    })?;
    let credits = Manifest::load(&files)?;
    observe!("selected credits";
        credits.pictures.len() => 2;
        credits.roll.scroll.height_pixels => 20325;
        credits.roll.final_hold_ticks => 180;
        credits.music.frames>0;
    );
    let font: BitmapFont = files.json(FONT)?;
    let meshes = layout(&credits, &font, &Default::default())?;
    assert!(!meshes.is_empty());
    for quad in meshes.iter().flat_map(|batch| batch.iter()) {
        assert!(quad.positions.iter().flatten().all(|v| v.is_finite()));
        assert!(quad.uv.iter().flatten().all(|v| v.is_finite()));
    }
    let game_over = GameOver::from_prepared(files.clone())?;
    observe!("installed library";
        game_over.art.choices => ["Load data", "Quit game"];
        files.keys().all(|path| !path.starts_with("assets/") && !path.ends_with(".preload.json"));
    );
    Ok(())
}
