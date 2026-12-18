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
    json(
        base.path(),
        DESCRIPTOR,
        &Descriptor {
            version: VERSION,
            game: GAME.into(),
        },
    )?;
    let key = Key::new("portraits/lloyd/neutral")?;
    let path = "portraits/lloyd/neutral/states/resting.ktx2";
    let native = "portraits/lloyd/neutral/native/base.ktx2";
    json(
        base.path(),
        &key.entry_path(),
        &json!({"kind":"states","size":[16,16],"initial":"resting","states":{"resting":path}}),
    )?;
    write(base.path(), path, &image(16)?)?;
    write(base.path(), native, &image(16)?)?;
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
                image: Some(0),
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
    json(
        base.path(),
        COPIES,
        &BTreeMap::from([(
            key.clone(),
            CopySource {
                images: vec![native.into()],
                copy: NativeCopy::build([16; 2], vec![[16; 2]], recipes.values())?,
            },
        )]),
    )?;
    let library = Library::open_paths(base.path(), &[modification.path().to_owned()])?;
    let mut retained = library.snapshot();
    let catalogue = retained.capture_catalogue::<Document>(&|| false)?;
    let bindings = Bindings::capture(&mut retained)?;
    let handle = u32::try_from(catalogue.resolve(bindings.portraits.target(851968)?)?)?;
    assert_eq!(
        catalogue.resolve(bindings.portraits.target(851969)?)?,
        handle as usize
    );
    let old_recipes = &bindings.recipes;
    let before =
        bindings.prepare_selected(&catalogue, [&key], &mut |p, l| retained.read_optional(p, l))?;
    assert_eq!(before[&handle].size, [16; 2]);
    assert_eq!(old_recipes[&0], old_recipes[&21]);
    assert_eq!(old_recipes[&12], PortraitRecipe::default());
    assert!(!old_recipes.contains_key(&1));
    // A pure texture layer changes no metadata or native cutout source.
    write(modification.path(), path, &image(31)?)?;
    let mut fresh = Library::open_paths(base.path(), &[modification.path().to_owned()])?.snapshot();
    let current = fresh.capture_catalogue::<Document>(&|| false)?;
    assert_eq!(
        serde_json::to_value(catalogue.get(&key)?)?,
        serde_json::to_value(current.get(&key)?)?
    );
    let changed = Bindings::capture(&mut fresh)?;
    let after =
        changed.prepare_selected(&current, [&key], &mut |p, l| fresh.read_optional(p, l))?;
    assert_eq!(after[&handle].states["resting"].size, [16; 2]);
    assert_eq!(after[&handle].scale, [1; 2]);
    assert_eq!(
        resonance_asset_writer::texture::dimensions(&fresh.read(path, 1 << 20)?)?,
        [31; 2]
    );
    assert_eq!(
        resonance_asset_writer::texture::dimensions(&retained.read(path, 1 << 20)?)?,
        [16; 2]
    );
    let mut edited_recipes = recipes.clone();
    edited_recipes.get_mut(&0).unwrap().tracks[0][0].ticks = 8;
    json(modification.path(), TRACKS, &edited_recipes)?;
    write(modification.path(), native, &image(32)?)?;
    let mut edited =
        Library::open_paths(base.path(), &[modification.path().to_owned()])?.snapshot();
    let catalogue = edited.capture_catalogue::<Document>(&|| false)?;
    let edited_bindings = Bindings::capture(&mut edited)?;
    let scaled = edited_bindings
        .prepare_selected(&catalogue, [&key], &mut |p, l| edited.read_optional(p, l))?;
    let scaled = &scaled[&handle];
    assert_eq!(scaled.scale, [2; 2]);
    assert_eq!(scaled.size, [16; 2]);
    assert_eq!(scaled.images[0].size, [16; 2]);
    let edited_recipes = &edited_bindings.recipes;
    assert_eq!(edited_recipes[&0].tracks[0][0].ticks, 8);
    assert_eq!(edited_recipes[&21].tracks[0][0].ticks, 180);
    assert_eq!(old_recipes[&0].tracks[0][0].ticks, 180);
    write(modification.path(), path, b"invalid selected texture")?;
    let mut invalid =
        Library::open_paths(base.path(), &[modification.path().to_owned()])?.snapshot();
    let catalogue = invalid.capture_catalogue::<Document>(&|| false)?;
    assert!(
        Bindings::capture(&mut invalid)?
            .prepare_selected(&catalogue, [&key], &mut |p, l| invalid.read_optional(p, l))
            .is_err()
    );
    Ok(())
}

#[test]
fn portrait_tracks_reject_conflicting_selectors_and_invalid_durations() -> Result<()> {
    let document = |frames| {
        json!({
            "kind":"states","size":[16,16],"initial":"resting",
            "states":{"resting":"portraits/a/states/resting.ktx2"},
            "tracks":{"blink":{"frames":frames}}
        })
    };
    for frames in [
        json!([]),
        json!([{"duration_ticks":0}]),
        json!([{"duration_ticks":1,"action":{"state":"missing"}}]),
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
    let invalid: Document = serde_json::from_value(
        json!({"kind":"states","size":[16,16],"initial":"absent","states":{}}),
    )?;
    assert!(invalid.validate().is_err());
    let recipe = |image, position| PortraitRecipe {
        tracks: [
            vec![PortraitFrame {
                ticks: 1,
                image: Some(image),
                position,
            }],
            vec![],
            vec![],
        ],
        repeat: [false; 3],
    };
    let first = recipe(1, [0, 0]);
    let second = recipe(2, [8, 8]);
    let images = vec![[16, 16], [8, 8], [8, 8]];
    let copy = NativeCopy::build([16, 16], images.clone(), [&first, &second])?;
    assert_eq!(
        copy.states.len(),
        3,
        "separate creations must not fabricate combined states"
    );
    let mut switched = initial_tiles([16, 16]);
    for frame in [&first.tracks[0][0], &second.tracks[0][0]] {
        copy_tiles([16, 16], &images, &mut switched, frame)?;
    }
    assert!(
        switched.iter().any(|tile| tile.image == 1) && switched.iter().any(|tile| tile.image == 2)
    );
    assert!(
        copy.states
            .keys()
            .all(|name| copy.tiles(name).unwrap() != switched),
        "a valid native timeline change remains executable without an invented HD mapping"
    );
    Ok(())
}
