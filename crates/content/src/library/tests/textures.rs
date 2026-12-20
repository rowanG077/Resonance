use super::*;

crate::scenarios! {
    setup { let fixture = Fixture::new(); }

    ktx_replacements_and_mips_stay_with_the_preparation {
        let path = "meshes/sign/wood.ktx2";
        let encode = |value| resonance_formats::ktx2::encode_levels(2, 2, &[&[value; 16], &[value; 4]]);
        let original = encode(17)?;
        let replacement = encode(31)?;
        fixture.put("base", path, &original);
        fixture.put("mod", path, &replacement);
        let library = fixture.open(&["mod"])?;
        let mut retained = library.snapshot();
        retained.verify(path, 4096, &replacement)?;
        let changed = encode(97)?;
        fixture.put("mod", path, &changed);
        library.snapshot().verify(path, 4096, &changed)?;
        retained.verify(path, 4096, &replacement)?;
        fixture.snapshot(&[])?.verify(path, 4096, &original)?;
        let files = prepare(retained, true)?;
        fs::remove_file(fixture.path(&format!("mod/{path}")))?;
        fs::remove_file(fixture.path(&format!("base/{path}")))?;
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
    }

    shared_filenames_are_private_to_the_layer_that_published_each_member {
        let sheet = "_packed/pages.ktx2";
        fixture.put("base", sheet, b"original");
        fixture.base(
            "sprites.collection.jsonc",
            json!({
            "sparks#blue": {"source":sheet},
            "sparks#green": {"source":sheet},
            "sparks#red": {"source":sheet}
            }),
        );
        fixture.put("blue", sheet, b"mod sheet");
        fixture.publish(
            "blue",
            "sprites.collection.jsonc",
            json!({"sparks#blue":{"source":sheet}}),
        );
        fixture.put("green", "media/sparks/green.ktx2", b"loose");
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
                capture.view().verify(name, 64, expected)?;
            }
            let files = prepare(capture.finish()?, true)?;
            assert_eq!(files.bindings().count(), members.len());
            let mut scene = library.snapshot().with_common(&files)?;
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
                scene.verify(name, 64, expected)?;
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
            library.snapshot().verify("sparks#blue", 64, expected)?;
            assert_eq!(
                library.provenance("sparks#blue", "$").unwrap().layer,
                order[1]
            );
        }
        fixture.write("blue/media/sparks/blue.ktx2", b"ambiguous");
    } => [fixture.open(&["blue"]).is_err()];

    language_selection_tracks_members_even_in_the_same_collection {
        let common = "_packed/common.ktx2";
        let french = "_packed/french.ktx2";
        crate::check::install! { fixture;
            "base" {
                common => bytes(b"common");
                french => bytes(b"fr");
                "media/takes/welcome.flac" => bytes(b"en");
                "atlas.collection.jsonc" => json {
                    "icons#menu": {"source":common},
                    "icons#first": {"source":common},
                    "icons#second": {"source":common},
                    "icons#mod": {"source":common},
                    "icons#region": {"source":common,"region":[0,0,1,1]},
                    "localization/french/icons#menu": {"source":french}
                };
            }
            "dub" {
                common => bytes(b"mod");
                "atlas.collection.jsonc" => json {"icons#mod":{"source":common}};
                "localization/japanese/media/takes/welcome.flac" => bytes(b"ja");
            }
        }
        let mods = fixture.packages(["dub"])?;
        let english = fixture.open(&["dub"])?;
        let translated = fixture.localized(&mods, "french", "japanese")?;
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
        snapshot.verify("takes#welcome", 64, b"ja")?;
        snapshot.verify("icons#menu", 64, b"fr")?;
        assert_eq!(
            translated.changed_localized_media(&english),
            BTreeSet::from(["icons#menu".into(), "takes#welcome".into()])
        );
        #[cfg(feature = "media-export")]
        {
            let [destination] = fixture.packages(["paint"])?;
            let path = "localization/english/media/icons/menu.ktx2";
            fixture.put("paint", path, b"override");
            for mods in [vec![], vec![destination.clone()]] {
                fixture.destinations(
                    &mods,
                    "icons#menu",
                    &[Destination::Conflict(&destination, path)],
                )?;
            }
        }
    }
}
