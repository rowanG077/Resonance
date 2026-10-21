use super::*;
use crate::library::{Library, Mod};
use serde_json::json;
use std::fs;

#[test]
fn menu_text_preserves_literal_prose_colors_buttons_and_empty_lines() -> Result<()> {
    let literal = "あ {plain text} \\ \"quoted\"\n\nlast line\n";
    let text: MenuText = serde_json::from_value(json!(literal))?;
    assert_eq!(text.lines.len(), 4);
    assert_eq!(serde_json::to_value(&text)?, json!(literal));
    let value = json!(["Press ", {"button":"a_pressed"}, "\n", {"color":"gold"},
        "Remaining:", {"color":"white"}, "%d"]);
    let text: MenuText = serde_json::from_value(value.clone())?;
    assert_eq!(
        text.lines,
        vec![
            vec![
                MenuSpan::Text {
                    text: "Press ".into(),
                    color: 9
                },
                MenuSpan::Button { sprite: 6 }
            ],
            vec![
                MenuSpan::Text {
                    text: "Remaining:".into(),
                    color: 8
                },
                MenuSpan::Text {
                    text: "%d".into(),
                    color: 9
                }
            ],
        ]
    );
    assert_eq!(serde_json::to_value(text)?, value);
    for bad in [
        json!({"lines":[]}),
        json!([{"button":6}]),
        json!([{"button":"missing"}]),
        json!([{"color":"missing"}]),
        json!([{"color":"red", "button":"a"}]),
        json!([{"kind":"text", "text":"old", "color":9}]),
        json!("tab\tcontrol"),
    ] {
        assert!(
            serde_json::from_value::<MenuText>(bad.clone()).is_err(),
            "accepted {bad}"
        );
    }
    assert!(serde_json::from_value::<SynopsisLine>(json!([{"button":"a"}])).is_err());
    assert!(serde_json::from_value::<SynopsisLine>(json!("two\nlines")).is_err());
    Ok(())
}

#[test]
fn menu_prose_mods_and_synopsis_updates_preserve_snapshot_and_fallback_behavior() -> Result<()> {
    let base = tempfile::tempdir()?;
    let overlay = tempfile::tempdir()?;
    fs::write(
        base.path().join(crate::library::DESCRIPTOR),
        serde_json::to_vec(&json!({
            "version": crate::library::VERSION, "game":"tales-of-symphonia"
        }))?,
    )?;
    let name = crate::menu_data::SYNOPSIS_PATH;
    let entry = |value| -> Result<SynopsisData> {
        Ok(SynopsisData {
            mappings: crate::library::Mappings::new(
                (0..SYNOPSIS_COUNT as u32)
                    .map(|id| (id, "departure".into()))
                    .collect(),
            )?,
            entries: [(
                "departure".into(),
                serde_json::from_value::<SynopsisEntry>(value)?,
            )]
            .into(),
            months: SYNOPSIS_MONTHS
                .map(|key| (key.into(), "month".into()))
                .into(),
        })
    };
    let original = entry(json!({
        "heading":"Journey", "title":"Departure", "text":["At home.",""],
        "updates":{"3":["Back again."]}
    }))?;
    fs::create_dir_all(base.path().join("game/menu"))?;
    fs::create_dir_all(overlay.path().join("game/menu"))?;
    fs::write(base.path().join(name), serde_json::to_vec(&original)?)?;
    fs::copy(base.path().join(name), overlay.path().join(name))?;
    let open = || {
        Library::open(
            base.path(),
            &[Mod {
                name: "prose".into(),
                root: overlay.path().into(),
            }],
        )
    };
    let library = open()?;
    let mut retained = library.snapshot();
    let original = retained.document::<SynopsisData>(name)?.record(0)?.clone();
    assert_eq!(original.lines(0), original.lines(2));
    assert_eq!(original.lines(1), original.lines(255));
    assert_ne!(original.lines(1), original.lines(3));
    fs::write(
        overlay.path().join(name),
        serde_json::to_vec(&entry(json!({
            "heading":"Journey", "title":"Departure", "text":["A new beginning."],
            "updates":{"2":[[{"color":"green"},"On the road."]],"3":[]}
        }))?)?,
    )?;
    let changed = open()?
        .snapshot()
        .document::<SynopsisData>(name)?
        .record(0)?
        .clone();
    assert_eq!(changed.lines(1)[0].0[0].text, "A new beginning.");
    assert_eq!(changed.lines(2)[0].0[0].color, 4);
    assert!(changed.lines(3).is_empty());
    let old = retained.document::<SynopsisData>(name)?.record(0)?.clone();
    assert_eq!(old.lines(1), original.lines(1));
    fs::copy(overlay.path().join(name), base.path().join(name))?;
    fs::remove_file(overlay.path().join(name))?;
    let patch = overlay.path().join("game/menu/synopsis.patch.sym");
    fs::write(
        &patch,
        r#"
        script assets; use assets::Synopsis; use std;
        pub fn patch(original: Synopsis) -> Synopsis {
            let mut journal = original;
            let mut entry = original.entries["departure"];
            entry.title = "An unwritten chapter";
            journal.entries = std::map::insert(journal.entries, "extra", entry);
            return journal;
        }
    "#,
    )?;
    let mut data = open()?.document::<SynopsisData>(name)?.clone();
    assert_eq!(data.entries["extra"].title, "An unwritten chapter");
    fs::remove_file(patch)?;
    fs::write(overlay.path().join(name), serde_json::to_vec(&data)?)?;
    let reopened = open()?;
    let journal = reopened.document::<SynopsisData>(name)?;
    assert_eq!(journal.entries, data.entries);
    assert!(std::ptr::eq(journal.record(0)?, journal.record(199)?));
    assert!(journal.mappings.iter().all(|(_, key)| key != "extra"));
    for (table, old, new) in [
        ("mappings", "42", "200"),
        ("months", "january", "januarius"),
    ] {
        let mut invalid = serde_json::to_value(journal)?;
        let values = invalid[table].as_object_mut().unwrap();
        let moved = values.remove(old).unwrap();
        values.insert(new.into(), moved);
        fs::write(overlay.path().join(name), serde_json::to_vec(&invalid)?)?;
        assert!(open().is_err(), "admitted {table} without {old}");
    }
    data.validate()?;
    data.entries
        .get_mut("extra")
        .unwrap()
        .updates
        .insert(4, Vec::new());
    assert!(data.validate().is_err());
    Ok(())
}
