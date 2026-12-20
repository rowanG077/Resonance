use super::*;
use crate::{
    battle_ui,
    diagnostics::Diagnostics,
    library::tests::{Fixture, expect_failure},
};
use serde_json::{Value, json};
#[test]
#[ignore = "requires current library; modded UI and missing-portrait policy, no media output"]
fn battle_roles_mod_independently_and_bad_portraits_stay_optional() -> Result<()> {
    let root = crate::library::tests::installed_root()?;
    let original: Value =
        crate::library::decode(&std::fs::read(root.join(battle_ui::document::PATH))?)?;
    let mut edited = original.clone();
    edited["commands"]["names"][4] = "Inventory".into();
    edited["commands"]["faces"][1] = json!([0, 0, 16, 16]);
    edited["meters"]["numbers"][1] = json!([[1, 2, 3, 255], [4, 5, 6, 255]]);
    let portrait = original["portraits"][0]["image"]
        .as_str()
        .context("Lloyd portrait path")?;
    let fixture = Fixture::new();
    let mods = fixture.packages(["overlay"])?;
    fixture.publish("overlay", battle_ui::document::PATH, edited);
    crate::library::validate_path(portrait)?;
    fixture.write(&format!("overlay/{portrait}"), b"invalid portrait texture");
    let library = crate::library::Library::open_paths(&root, &mods)?;
    let capture = |diagnostics: &Diagnostics| {
        battle_ui::document::capture(&mut library.prepare(diagnostics.clone(), &|| false))
    };
    expect_failure(capture(&Diagnostics::new(true)), &[portrait]);
    let diagnostics = Diagnostics::new(false);
    let mut art = capture(&diagnostics)?;
    assert!(art.portraits[0].is_none());
    assert!(art.portraits[1..].iter().all(Option::is_some));
    assert_eq!(art.commands.names[4], "Inventory");
    assert_eq!(art.commands.faces[1], [0, 0, 16, 16]);
    assert_eq!(art.meters.numbers[1], [[1, 2, 3, 255], [4, 5, 6, 255]]);
    assert_eq!(art.commands.names[0], original["commands"]["names"][0]);
    assert!(diagnostics.entries().iter().any(|entry| entry.scope == "battle portrait image" && entry.message.contains(portrait)));
    assert!(diagnostics.has_errors());
    // A mod can move its 24×24 emblem right up to either sheet edge.
    art.notices.icon_origins[0] = [20, 30];
    art.notices.icons[0].offset = [-20, 458];
    art.validate_layout()?;
    for offset in [[-21, 458], [-20, 459]] {
        art.notices.icons[0].offset = offset;
        assert!(art.validate_layout().is_err(), "accepted offset {offset:?}");
    }
    crate::check::reject_changes::<battle_ui::Art<String>>(
        &original,
        [("/version", 44.into()), ("/commands/names", json!(["bad"]))],
    );
    Ok(())
}
