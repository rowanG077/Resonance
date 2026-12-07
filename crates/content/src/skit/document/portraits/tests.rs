use super::*;
use crate::library::tests::{Fixture, expect_failure};
use serde_json::json;

fn image(size: u32) -> Result<Vec<u8>> {
    Ok(resonance_formats::ktx2::encode_rgba8(
        size,
        size,
        &vec![255; (size * size * 4) as usize],
    )?)
}

#[test]
fn portrait_dimensions_shared_selectors_and_mod_edits_follow_current_files() -> Result<()> {
    let f = Fixture::new();
    let mods = f.packages(["faces"])?;
    let open = || f.open_packages(&mods);
    let key = Key::new("portraits/lloyd/neutral")?;
    let face = "portraits/lloyd/neutral/base.ktx2";
    let eyes = "portraits/lloyd/neutral/cutout-0001.ktx2";
    f.base(
        &key.entry_path(),
        json!({"images":[
                {"name":"base","image":face,"size":[16,16]},
                {"name":"eyes","image":eyes,"size":[8,8]}
        ]}),
    );
    f.write(&format!("base/{face}"), image(16)?);
    f.write(&format!("base/{eyes}"), image(8)?);
    f.base(
        PATH,
        NativeBindings::new([(851968, key.clone()), (851969, key.clone())])?,
    );
    let still = PortraitRecipe::default();
    let blink = PortraitRecipe {
        tracks: [
            vec![PortraitFrame {
                ticks: 180,
                image: Some(1),
                position: [0; 2],
            }],
            vec![],
            vec![],
        ],
        repeat: [true, false, false],
    };
    let recipes: BTreeMap<_, _> = [
        (12, still.clone()),
        (13, still),
        (0, blink.clone()),
        (21, blink),
    ]
    .into();
    f.base(TRACKS, &recipes);
    let prepare = |snapshot: &mut Snapshot| -> Result<_> {
        let doc = snapshot.capture_resource(&key)?;
        let scale = doc.prepare(snapshot, &|| false)?;
        Ok((doc, scale))
    };
    let library = open()?;
    library.check_media_references()?;
    let mut retained = library.snapshot();
    let bindings = Bindings::load(&mut Metadata::Capture(&mut retained))?;
    assert_eq!(bindings.portraits.target(851968)?, &key);
    assert_eq!(bindings.portraits.target(851969)?, &key);
    assert_eq!(bindings.recipes[&0], bindings.recipes[&21]);
    let (before, _) = prepare(&mut retained)?;
    assert_eq!(before.size(), [16; 2]);
    assert_eq!(before.images[1].image, eyes);

    // Replacing one cutout leaves the base and the previous snapshot intact.
    let replacement = resonance_formats::ktx2::encode_rgba8(8, 8, &[10; 8 * 8 * 4])?;
    f.write(&format!("faces/{eyes}"), &replacement);
    let mut fresh = open()?.snapshot();
    assert_eq!(prepare(&mut fresh)?.1, [1; 2]);
    assert_eq!(&*fresh.read(eyes, 1 << 20)?, replacement);
    assert_eq!(&*retained.read(eyes, 1 << 20)?, image(8)?);
    assert_eq!(fresh.read(face, 1 << 20)?, retained.read(face, 1 << 20)?);

    // A higher density replacement needs matching cutouts for texture copies.
    f.write(&format!("faces/{face}"), image(32)?);
    assert!(prepare(&mut open()?.snapshot()).is_err());
    f.write(&format!("faces/{eyes}"), image(16)?);
    let mut edited_recipes = recipes;
    edited_recipes.get_mut(&0).unwrap().tracks[0][0].ticks = 8;
    f.publish("faces", TRACKS, edited_recipes);
    let mut edited = open()?.snapshot();
    let (scaled, scale) = prepare(&mut edited)?;
    crate::observe!("portrait scale and duration";
        scale => [2; 2];
        scaled.size() => [16; 2];
        Bindings::load(&mut Metadata::Capture(&mut edited))?.recipes[&0].tracks[0][0].ticks => 8;
        bindings.recipes[&0].tracks[0][0].ticks => 180;
    );

    f.publish(
        "faces",
        &key.entry_path(),
        json!({"images":[
            {"name":"base","image":"missing.ktx2","size":[16,16]}
        ]}),
    );
    let library = open()?;
    expect_failure(library.check_media_references(), &["missing.ktx2"]);
    assert!(prepare(&mut library.snapshot()).is_err());
    Ok(())
}

#[test]
fn portrait_tracks_reject_conflicting_selectors_and_invalid_durations() -> Result<()> {
    let document = |frames| {
        json!({
            "images":[{"name":"base","image":"portraits/a/base.ktx2","size":[16,16]}],
            "tracks":{"blink":{"frames":frames}}
        })
    };
    for frames in [
        json!([]),
        json!([{"duration_ticks":0}]),
        json!([{"duration_ticks":1,"layer":{"image":"missing","position":[0,0]}}]),
        json!([{"duration_ticks":1,"layer":{"image":"base","position":[0,8]}}]),
    ] {
        assert!(
            serde_json::from_value::<Document>(document(frames))?
                .validate()
                .is_err()
        );
    }
    // Authored names do not inherit the original timeline's byte cursor limit.
    serde_json::from_value::<Document>(document(json!(vec![json!({"duration_ticks":1}); 256])))?
        .validate()?;
    crate::observe!("untyped portrait selectors";
        serde_json::from_value::<NamedFrame>(json!({"duration_ticks":1,"mouthh":{}})).is_err();
        serde_json::from_str::<NativeBindings<Document>>(r#"{"1":"portraits/a","01":"portraits/b"}"#).is_err();
    );
    let invalid: Document = serde_json::from_value(json!({"images":[]}))?;
    assert!(invalid.validate().is_err());
    Ok(())
}
