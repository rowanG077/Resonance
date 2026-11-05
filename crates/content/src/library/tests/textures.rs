use super::*;

#[test]
fn ktx_replacements_and_mips_stay_with_the_preparation() -> Result<()> {
    let fixture = Fixture::new();
    let path = "meshes/sign/wood.ktx2";
    let encode = |value| resonance_formats::ktx2::encode_levels(2, 2, &[&[value; 16], &[value; 4]]);
    let original = encode(17)?;
    let replacement = encode(31)?;
    fixture.write(&format!("base/{path}"), &original);
    fixture.write(&format!("mod/{path}"), &replacement);
    let library = fixture.open(&["mod"])?;
    let mut retained = library.snapshot();
    assert_eq!(retained.read(path, 4096)?.as_ref(), replacement);
    let changed = encode(97)?;
    fixture.write(&format!("mod/{path}"), &changed);
    assert_eq!(library.snapshot().read(path, 4096)?.as_ref(), changed);
    assert_eq!(retained.read(path, 4096)?.as_ref(), replacement);
    assert_eq!(
        fixture.open(&[])?.snapshot().read(path, 4096)?.as_ref(),
        original
    );
    let files = prepare(retained, true)?;
    fs::remove_file(fixture.0.path().join(format!("mod/{path}")))?;
    fs::remove_file(fixture.0.path().join(format!("base/{path}")))?;
    assert_eq!(files.read(path)?.as_ref(), replacement);
    assert!(library.snapshot().read(path, 4096).is_err());
    #[cfg(feature = "media-export")]
    {
        let path = "base/media/sign/wood.ktx2";
        // Admission stays lazy, but export must reject a valid header with incomplete mips.
        fixture.write(path, &original[..original.len() - 1]);
        let asset = editable::Asset::open(&fixture.path("base"), &[], "sign#wood")?;
        assert!(asset.reader().is_err());
        fixture.write(path, &original);
        assert_eq!(read_all(asset.reader()?)?, original);
    }
    Ok(())
}

#[test]
fn shared_filenames_are_private_to_the_layer_that_published_each_member() -> Result<()> {
    let fixture = Fixture::new();
    let sheet = "_packed/pages.ktx2";
    fixture.write("base/_packed/pages.ktx2", b"original");
    fixture.publish(
        "base",
        "sprites.collection.jsonc",
        json!({
            "sparks#blue": {"source":sheet},
            "sparks#green": {"source":sheet},
            "sparks#red": {"source":sheet}
        }),
    );
    fixture.write("blue/_packed/pages.ktx2", b"mod sheet");
    fixture.publish(
        "blue",
        "sprites.collection.jsonc",
        json!({
            "sparks#blue": {"source":sheet}
        }),
    );
    fixture.write("green/media/sparks/green.ktx2", b"loose");
    #[cfg(feature = "media-export")]
    {
        use Destination::*;
        let [target] = fixture.packages(["blue"])?;
        fixture.destinations(
            &[],
            "sparks#blue",
            &[Conflict(&target, "sprites.collection.jsonc")],
        )?;
        fixture.destinations(
            &[],
            "sparks#red",
            &[Write(&target, "media/sparks/red.ktx2")],
        )?;
    }
    for order in [["green", "blue"], ["blue", "green"]] {
        let library = fixture.open(&order)?;
        let capture = library.snapshot().concurrent();
        let members = [
            ("sparks#blue", "mod sheet"),
            ("sparks#green", "loose"),
            ("sparks#red", "original"),
        ];
        for (name, expected) in members {
            assert_eq!(&*capture.view().read(name, 64)?, expected.as_bytes());
        }
        let files = prepare(capture.finish()?, true)?;
        assert_eq!(files.bindings().count(), members.len());
        let mut scene = library.snapshot_with(&files)?;
        let detached = files.without_library();
        assert_ne!(
            detached.resolve("sparks#red")?.source,
            detached.resolve("sparks#blue")?.source
        );
        for private in [sheet, "_sources/0/_packed/pages.ktx2"] {
            assert!(scene.read(private, 64).is_err());
            assert!(scene.open_stream(private).is_err());
            assert!(!detached.contains_key(private));
        }
        for (name, expected) in members {
            assert_eq!(&*detached.read(name)?, expected.as_bytes());
            assert_eq!(&*scene.read(name, 64)?, expected.as_bytes());
        }
        assert!(!library.contains_key(sheet));
        assert_eq!(library.overrides().count(), 2);
    }
    fixture.write("green/media/sparks/blue.ktx2", b"later");
    for (order, expected) in [
        (["green", "blue"], "mod sheet"),
        (["blue", "green"], "later"),
    ] {
        let library = fixture.open(&order)?;
        assert_eq!(
            &*library.snapshot().read("sparks#blue", 64)?,
            expected.as_bytes()
        );
        assert_eq!(
            library.provenance("sparks#blue", "$").unwrap().layer,
            order[1]
        );
    }
    fixture.write("blue/media/sparks/blue.ktx2", b"ambiguous");
    assert!(fixture.open(&["blue"]).is_err());
    Ok(())
}

#[test]
fn language_selection_tracks_members_even_in_the_same_collection() -> Result<()> {
    let fixture = Fixture::new();
    fixture.write("base/_packed/common.ktx2", b"common");
    fixture.write("base/_packed/french.ktx2", b"fr");
    fixture.publish(
        "base",
        "atlas.collection.jsonc",
        json!({
            "icons#menu": {"source":"_packed/common.ktx2"},
            "icons#first": {"source":"_packed/common.ktx2"},
            "icons#second": {"source":"_packed/common.ktx2"},
            "icons#mod": {"source":"_packed/common.ktx2"},
            "icons#region": {"source":"_packed/common.ktx2","region":[0,0,1,1]},
            "localization/french/icons#menu": {"source":"_packed/french.ktx2"}
        }),
    );
    fixture.write("dub/_packed/common.ktx2", b"mod");
    fixture.publish(
        "dub",
        "atlas.collection.jsonc",
        json!({"icons#mod":{"source":"_packed/common.ktx2"}}),
    );
    fixture.write("dub/localization/japanese/media/takes/welcome.flac", b"ja");
    fixture.write("base/media/takes/welcome.flac", b"en");
    let mods = fixture.packages(["dub"])?;
    let english = fixture.open(&["dub"])?;
    let translated =
        Library::open_paths_with_languages(&fixture.path("base"), &mods, "french", "japanese")?;
    for library in [&english, &translated] {
        let names = [
            "icons#menu",
            "icons#first",
            "icons#second",
            "icons#mod",
            "icons#region",
        ];
        assert_eq!(
            library.texture_aliases(names),
            HashMap::from([("icons#second", "icons#first")])
        );
    }
    let mut snapshot = translated.snapshot();
    assert_eq!(&*snapshot.read("takes#welcome", 64)?, b"ja");
    assert_eq!(&*snapshot.read("icons#menu", 64)?, b"fr");
    assert_eq!(
        translated.changed_localized_media(&english),
        BTreeSet::from(["icons#menu".into(), "takes#welcome".into()])
    );
    #[cfg(feature = "media-export")]
    {
        let [destination] = fixture.packages(["paint"])?;
        let path = "localization/english/media/icons/menu.ktx2";
        fixture.write(&format!("paint/{path}"), b"override");
        for mods in [vec![], vec![destination.clone()]] {
            fixture.destinations(
                &mods,
                "icons#menu",
                &[Destination::Conflict(&destination, path)],
            )?;
        }
    }
    Ok(())
}
