use super::*;
use crate::{battle_ui, diagnostics::Diagnostics};
use serde_json::{Value, json};
use std::path::PathBuf;

fn root() -> Result<PathBuf> {
    Ok(std::env::var_os("RESONANCE_TEST_ASSETS")
        .context("set RESONANCE_TEST_ASSETS")?
        .into())
}

#[test]
#[ignore = "requires current library; modded named UI and missing-portrait policy, no media output"]
fn named_battle_roles_mod_independently_and_bad_portraits_stay_optional() -> Result<()> {
    let root = root()?;
    let original: Value =
        crate::library::decode(&std::fs::read(root.join(battle_ui::document::PATH))?)?;
    let mut edited = original.clone();
    edited["commands"]["names"]["items"] = "Inventory".into();
    edited["commands"]["faces"]["colette"] = json!([0, 0, 16, 16]);
    edited["meters"]["numbers"]["tp"] = json!([[1, 2, 3, 255], [4, 5, 6, 255]]);
    let portrait = original["portraits"]["lloyd"]["image"]
        .as_str()
        .context("Lloyd portrait path")?;
    let overlay = tempfile::tempdir()?;
    crate::library::init_mod(overlay.path())?;
    for (path, bytes) in [
        (battle_ui::document::PATH, serde_json::to_vec(&edited)?),
        (portrait, b"invalid portrait texture".to_vec()),
    ] {
        let path = overlay.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, bytes)?;
    }
    let library = crate::library::Library::open_paths(&root, &[overlay.path().to_owned()])?;
    let capture = |diagnostics: &Diagnostics| {
        battle_ui::document::capture(&mut library.snapshot(), diagnostics, &|| false)
    };
    let error = capture(&Diagnostics::new(true))
        .err()
        .context("invalid portrait accepted")?;
    assert!(format!("{error:#}").contains(portrait), "{error:#}");
    let diagnostics = Diagnostics::new(false);
    let mut art = capture(&diagnostics)?;
    assert!(art.portraits[0].is_none());
    assert!(art.portraits[1..].iter().all(Option::is_some));
    assert_eq!(art.commands.names[4], "Inventory");
    assert_eq!(art.commands.faces[1], [0, 0, 16, 16]);
    assert_eq!(art.meters.numbers[1], [[1, 2, 3, 255], [4, 5, 6, 255]]);
    assert_eq!(
        art.commands.names[0],
        original["commands"]["names"]["techniques"]
    );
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
    let mut invalid = original.clone();
    invalid["version"] = 44.into();
    assert!(serde_json::from_value::<battle_ui::Art<String>>(invalid).is_err());
    let mut invalid = original;
    invalid["commands"]["names"]["invented"] = "bad".into();
    assert!(serde_json::from_value::<battle_ui::Art<String>>(invalid).is_err());
    Ok(())
}
