use super::*;
use crate::library::{DESCRIPTOR, Descriptor, GAME, Library, VERSION};
use serde_json::json;
use std::fs;

fn image(size: u32) -> Result<Vec<u8>> {
    Ok(resonance_asset_writer::ktx2::encode_rgba8(
        size,
        size,
        &vec![255; (size * size * 4) as usize],
    )?)
}
fn write(root: &std::path::Path, path: &str, bytes: &[u8]) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, bytes)?;
    Ok(())
}
fn json(root: &std::path::Path, path: &str, value: &impl Serialize) -> Result<()> {
    write(root, path, &serde_json::to_vec(value)?)
}

#[test]
fn portrait_dimensions_shared_selectors_and_mod_edits_follow_current_files() -> Result<()> {
    let base = tempfile::tempdir()?;
    let modification = tempfile::tempdir()?;
    crate::library::init_mod(modification.path())?;
    json(
        base.path(),
        DESCRIPTOR,
        &Descriptor {
            version: VERSION,
            game: GAME.into(),
        },
    )?;
    let key = Key::new("portraits/lloyd/neutral")?;
    let face = "portraits/lloyd/neutral/base.ktx2";
    let eyes = "portraits/lloyd/neutral/cutout-0001.ktx2";
    json(
        base.path(),
        &key.entry_path(),
        &json!({"images":[
            {"name":"base","image":face,"size":[16,16]},
            {"name":"eyes","image":eyes,"size":[8,8]}
        ]}),
    )?;
    write(base.path(), face, &image(16)?)?;
    write(base.path(), eyes, &image(8)?)?;
    json(
        base.path(),
        PATH,
        &NativeBindings::new([(851968, key.clone()), (851969, key.clone())])?,
    )?;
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
    json(base.path(), TRACKS, &recipes)?;
    let open = || Library::open_paths(base.path(), &[modification.path().to_owned()]);
    let prepare = |snapshot: &mut Snapshot| {
        snapshot
            .capture_resource(&key)?
            .prepare(snapshot, &|| false)
    };
    let library = open()?;
    library.check_media_references()?;
    let mut retained = library.snapshot();
    let bindings = Bindings::capture(&mut retained)?;
    assert_eq!(bindings.portraits.target(851968)?, &key);
    assert_eq!(bindings.portraits.target(851969)?, &key);
    assert_eq!(bindings.recipes[&0], bindings.recipes[&21]);
    let before = prepare(&mut retained)?;
    assert_eq!(before.size, [16; 2]);
    assert_eq!(before.images[1].image, eyes);

    // Replacing one cutout leaves the base and the previous snapshot intact.
    let replacement = resonance_asset_writer::ktx2::encode_rgba8(8, 8, &[10; 8 * 8 * 4])?;
    write(modification.path(), eyes, &replacement)?;
    let mut fresh = open()?.snapshot();
    assert_eq!(prepare(&mut fresh)?.scale, [1; 2]);
    assert_eq!(&*fresh.read(eyes, 1 << 20)?, replacement);
    assert_eq!(&*retained.read(eyes, 1 << 20)?, image(8)?);
    assert_eq!(fresh.read(face, 1 << 20)?, retained.read(face, 1 << 20)?);

    // A higher density replacement needs matching cutouts for texture copies.
    write(modification.path(), face, &image(32)?)?;
    assert!(prepare(&mut open()?.snapshot()).is_err());
    write(modification.path(), eyes, &image(16)?)?;
    let mut edited_recipes = recipes;
    edited_recipes.get_mut(&0).unwrap().tracks[0][0].ticks = 8;
    json(modification.path(), TRACKS, &edited_recipes)?;
    let mut edited = open()?.snapshot();
    let scaled = prepare(&mut edited)?;
    assert_eq!(scaled.scale, [2; 2]);
    assert_eq!(scaled.size, [16; 2]);
    assert_eq!(
        Bindings::capture(&mut edited)?.recipes[&0].tracks[0][0].ticks,
        8
    );
    assert_eq!(bindings.recipes[&0].tracks[0][0].ticks, 180);

    json(
        modification.path(),
        &key.entry_path(),
        &json!({"images":[{"name":"base","image":"missing.ktx2","size":[16,16]}]}),
    )?;
    let library = open()?;
    let error = format!("{:#}", library.check_media_references().unwrap_err());
    assert!(error.contains("missing.ktx2"), "{error}");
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
    assert!(serde_json::from_value::<NamedFrame>(json!({"duration_ticks":1,"mouthh":{}})).is_err());
    assert!(
        serde_json::from_str::<NativeBindings<Document>>(
            r#"{"1":"portraits/a","01":"portraits/b"}"#
        )
        .is_err()
    );
    let invalid: Document = serde_json::from_value(json!({"images":[]}))?;
    assert!(invalid.validate().is_err());
    Ok(())
}
