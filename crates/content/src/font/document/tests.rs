use super::*;
use crate::library::tests::Fixture;
use serde_json::{Value, json};

fn fixture() -> Value {
    json!({"texture":"fonts/test/atlas.ktx2", "width":16, "height":8, "line_height":8,
    "glyphs":[
        {"characters":"AB😀","rect":[0,0,4,8],"advance":4},
        {"characters":"C","rect":[4,0,2,8],"advance":3}
    ]})
}

#[test]
fn font_groups_share_edits_without_alias_resolution_and_keep_explicit_coverage() -> Result<()> {
    let files = Fixture::new();
    let path = "fonts/test/font.jsonc";
    files.write("base/fonts/test/atlas.ktx2", b"captured atlas");
    for layer in ["base", "font"] {
        files.publish(layer, path, fixture());
    }
    let library = files.open(&["font"])?;
    let mut retained = library.snapshot();
    let original = crate::preparation::font(&mut retained, path)?;
    crate::observe!("original glyph groups";
        original.glyphs[&'A'] => original.glyphs[&'😀'];
        original.glyphs[&'C'] => Glyph { rect: [4, 0, 2, 8], advance: 3 };
        original.validate_text("AB😀C").is_ok();
        original.validate_text("Z").is_err();
    );
    original.validate_text("A B")?;
    assert!(
        original
            .validate_message("A B", crate::font::Spacing::Font)
            .is_err()
    );
    let mut edited = fixture();
    edited["glyphs"][0]["advance"] = json!(5);
    edited["glyphs"][0]["rect"] = json!([8, 0, 4, 8]);
    // Give B its own glyph by removing it from the shared entry.
    edited["glyphs"][0]["characters"] = json!("A😀");
    edited["glyphs"].as_array_mut().unwrap().push(json!({
        "characters":"BZ", "rect":[4,0,4,8], "advance":2
    }));
    files.publish("font", path, edited);
    let current = crate::preparation::font(&mut files.snapshot(&["font"])?, path)?;
    crate::observe!("edited glyph groups";
        current.glyphs[&'A'] => Glyph { rect: [8, 0, 4, 8], advance: 5 };
        current.glyphs[&'😀'] => current.glyphs[&'A'];
        current.glyphs[&'B'] => current.glyphs[&'Z'];
        current.glyphs[&'B'].advance => 2;
        current.glyphs[&'C'] => original.glyphs[&'C'];
    );
    for mut snapshot in [retained, library.snapshot()] {
        assert_eq!(
            crate::preparation::font(&mut snapshot, path)?.glyphs,
            original.glyphs
        );
    }
    let reloaded: BitmapFont = serde_json::from_value(serde_json::to_value(&current)?)?;
    assert_eq!(reloaded.glyphs, current.glyphs);
    Ok(())
}

#[test]
fn font_groups_reject_duplicates_empty_entries_and_the_old_document_shape() -> Result<()> {
    for value in [
        json!({"characters":"AA","rect":[0,0,4,8],"advance":4}),
        json!({"characters":["A","A"],"rect":[0,0,4,8],"advance":4}),
        json!({"characters":"","rect":[0,0,4,8],"advance":4}),
        json!({"characters":[],"rect":[0,0,4,8],"advance":4}),
        json!({"characters":"A","rect":[0,0,4,8],"advance":4,"alias":"B"}),
    ] {
        let mut document = fixture();
        document["glyphs"] = json!([value]);
        crate::check::unreadable::<BitmapFont>(&document);
    }
    let mut duplicate = fixture();
    duplicate["glyphs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"characters":"A","rect":[8,0,4,8],"advance":4}));
    crate::check::unreadable::<BitmapFont>(&duplicate);
    crate::check::reject_changes::<BitmapFont>(
        &fixture(),
        [
            ("/version", json!(1)),
            ("/glyphs", json!({"A":{"rect":[0,0,4,8],"advance":4}})),
        ],
    );
    let mut outside = fixture();
    outside["glyphs"][0]["rect"] = json!([16, 0, 4, 8]);
    assert!(
        serde_json::from_value::<BitmapFont>(outside)?
            .validate()
            .is_err()
    );
    Ok(())
}
