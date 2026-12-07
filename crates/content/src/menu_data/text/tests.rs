use super::*;
use crate::library::tests::Fixture;
use crate::observe;
use serde_json::json;
use std::fs;

#[test]
fn menu_text_preserves_literal_prose_colors_buttons_and_empty_lines() -> Result<()> {
    let literal = "あ {plain text} \\ \"quoted\"\n\nlast line\n";
    let text: MenuText = serde_json::from_value(json!(literal))?;
    observe!(text.lines.len() => 4, serde_json::to_value(&text)? => json!(literal));
    let value = json!(["Press ", {"button":"a_pressed"}, "\n", {"color":"gold"},
        "Remaining:", {"color":"white"}, "%d"]);
    let text: MenuText = serde_json::from_value(value.clone())?;
    let plain = |text: &str, color| MenuSpan::Text {
        text: text.into(),
        color,
    };
    assert_eq!(
        text.lines,
        vec![
            vec![plain("Press ", 9), MenuSpan::Button { sprite: 6 }],
            vec![plain("Remaining:", 8), plain("%d", 9)],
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
        crate::check::unreadable::<MenuText>(&bad);
    }
    crate::check::unreadable::<SynopsisLine>(&json!([{"button":"a"}]));
    crate::check::unreadable::<SynopsisLine>(&json!("two\nlines"));
    Ok(())
}

#[test]
fn menu_prose_mods_and_synopsis_updates_preserve_snapshot_and_fallback_behavior() -> Result<()> {
    let fixture = Fixture::new();
    let open = || fixture.open(&["prose"]);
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
    fixture.base(name, &original);
    fixture.publish("prose", name, &original);
    let library = open()?;
    let mut retained = library.snapshot();
    let original = retained.document::<SynopsisData>(name)?.record(0)?.clone();
    observe!(original.lines(0) => original.lines(2), original.lines(1) => original.lines(255));
    assert_ne!(original.lines(1), original.lines(3));
    let updated = entry(json!({
        "heading":"Journey", "title":"Departure", "text":["A new beginning."],
        "updates":{"2":[[{"color":"green"},"On the road."]],"3":[]}
    }))?;
    fixture.publish("prose", name, &updated);
    let changed = open()?
        .snapshot()
        .document::<SynopsisData>(name)?
        .record(0)?
        .clone();
    crate::observe!("edited menu lines";
        changed.lines(1)[0].text().texts().next() => Some("A new beginning.");
        matches!(changed.lines(2)[0].text().single_line()?[0], MenuSpan::Text { color: 4, .. });
        changed.lines(3).is_empty();
    );
    let old = retained.document::<SynopsisData>(name)?.record(0)?.clone();
    assert_eq!(old.lines(1), original.lines(1));
    fixture.base(name, updated);
    fs::remove_file(fixture.path("prose").join(name))?;
    let patch = "game/menu/synopsis.patch.sym";
    fixture.change(
        "prose",
        patch,
        "Synopsis",
        r#"
          let mut entry = original.entries["departure"];
          entry.title = "An unwritten chapter";
          value.entries = std::map::insert(value.entries, "extra", entry);
    "#,
    );
    let mut data = open()?.document::<SynopsisData>(name)?.clone();
    assert_eq!(data.entries["extra"].title, "An unwritten chapter");
    fs::remove_file(fixture.path("prose").join(patch))?;
    fixture.publish("prose", name, &data);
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
        fixture.publish("prose", name, invalid);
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
