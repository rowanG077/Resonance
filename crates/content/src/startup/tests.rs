use super::*;
use crate::library::tests::Fixture;
use serde_json::json;
use std::fs;

pub(super) fn namespace() -> Fixture {
    let fixture = Fixture::new();
    for field in ["day", "night"] {
        fixture.base(&format!("fields/{field}/field.jsonc"),json!({
           "script":"scripts/title.sym","scene":"scenes/title.jsonc","actors":"actors/title.jsonc"
        }));
    }
    crate::check::install! { fixture, "base";
        "audio/music/title/music.jsonc" => json {"file":"music.flac"};
        "audio/menu.jsonc" => json {"version":super::VERSION,"cues":{}};
    }
    fixture
}

pub(super) fn title(artwork: serde_json::Value) -> serde_json::Value {
    json!({"day_field":"fields/day","night_field":"fields/night",
        "music":"audio/music/title","cues":"audio/menu.jsonc","artwork":artwork})
}

#[test]
fn title_uses_explicit_artwork_and_retains_mod_snapshots() -> Result<()> {
    let f = namespace();
    // The consumer binds behavior to names, not to a source array index. One
    // drawing entry is a valid mod; unused art and skipped boot need not exist.
    let mut definition: Definition = serde_json::from_value(title(json!([
        {"image":"normal.ktx2","size":[128,32],"selected_image":{"image":"selected.ktx2","size":[128,32]},
            "choice":"continue","top":100}
    ])))?;
    f.base(PATH, &definition);
    f.write("base/normal.ktx2", b"normal");
    f.write("base/selected.ktx2", b"selected");
    let library = f.open(&[])?;
    let mut retained = library.snapshot();
    let (title, boot) = capture(&mut retained, false, &|| false)?;
    let art = title.artwork;
    assert!(boot.is_none());
    assert_eq!(art.len(), 1);
    assert_eq!(art[0].choice.unwrap().row(), 1);
    assert_eq!(&*retained.read("normal.ktx2", 1024)?, b"normal");

    definition.artwork[0].image.path = "replacement.ktx2".into();
    definition.artwork[0].top = 300.;
    definition.artwork[0].choice = Some(Choice::NewGame);
    f.publish("title", PATH, &definition);
    f.write("title/replacement.ktx2", b"replacement");
    let mut snapshot = f.snapshot(&["title"])?;
    let (changed, _) = capture(&mut snapshot, false, &|| false)?;
    let changed = changed.artwork;
    assert_eq!(changed[0].top, 300.);
    assert_eq!(changed[0].choice.unwrap().row(), 0);
    assert_eq!(&*snapshot.read("replacement.ktx2", 1024)?, b"replacement");
    assert_eq!(art[0].top, 100.);
    assert_eq!(art[0].image.path, "normal.ktx2");
    fs::remove_file(f.path("base/selected.ktx2"))?;
    assert!(capture(&mut library.snapshot(), false, &|| false).is_err());
    assert_eq!(&*retained.read("selected.ktx2", 1024)?, b"selected");
    assert!(capture(&mut retained, false, &|| true).is_err());
    Ok(())
}

#[test]
fn title_rejects_ambiguous_or_unsafe_artwork_without_a_legacy_reader() -> Result<()> {
    let value = title(json!([{"image":"logo.ktx2","size":[128,32],"top":24}]));
    let mut definition: Definition = serde_json::from_value(value.clone())?;
    definition.validate()?;
    definition.artwork[0].selected_image = Some(crate::font::UiTexture {
        path: "selected.ktx2".into(),
        width: 128,
        height: 32,
    });
    assert!(definition.validate().is_err());
    definition.artwork[0].choice = Some(Choice::Customize);
    definition.validate()?;
    definition.artwork[0].selected_image.as_mut().unwrap().path = "../outside.ktx2".into();
    assert!(definition.validate().is_err());
    crate::check::reject_changes::<Definition>(
        &value,
        [("/version", json!(1)), ("/artwork/0/index", json!(2))],
    );
    Ok(())
}
