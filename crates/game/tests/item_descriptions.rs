mod common;
use anyhow::Result;
use common::gameplay;
use resonance_content::{
    items::{Description, DescriptionKey, Entry, Key},
    library::Library,
    menu_data::MenuData,
    session::SessionData,
};
use resonance_events::party::Party;

#[test]
#[ignore = "requires current item library; metadata-only mod preparation"]
fn named_status_description_edits_share_text_without_changing_gameplay() -> Result<()> {
    let retained = gameplay(&common::library(), true)?;
    let original = MenuData::load(&retained)?;
    let half = Key::new("items/faerie-ring")?;
    let third = Key::new("items/emerald-ring")?;
    let custom = DescriptionKey::new("equipment-descriptions/custom-discount")?;
    let half_caption = DescriptionKey::new("equipment-descriptions/half-tp-cost")?;
    let third_caption = DescriptionKey::new("equipment-descriptions/third-tp-cost")?;
    let catalogue = retained.catalogue::<Entry>()?;
    let mut faerie = catalogue.get(&half)?.clone();
    let mut emerald = catalogue.get(&third)?.clone();
    let edits = tempfile::tempdir()?;
    let save = |faerie: &Entry, emerald: &Entry, description: &Description| -> Result<Library> {
        common::write_mod(edits.path(), &half.entry_path(), faerie)?;
        common::write_mod(edits.path(), &third.entry_path(), emerald)?;
        common::write_mod(edits.path(), &custom.entry_path(), description)?;
        common::mod_library("description edits", edits.path())
    };
    faerie.properties.descriptions = vec![custom.clone()];
    let library = save(
        &faerie,
        &emerald,
        &Description::new("Edited discount".into(), vec![]),
    )?;
    let files = gameplay(&library, true)?;
    let menus = MenuData::load(&files)?;
    let data = SessionData::load(&files)?;
    let mut member = Party::new(&data, Default::default())?.members[0].clone();
    member.equipment = [
        None,
        None,
        None,
        Some(third.clone()),
        Some(half.clone()),
        None,
    ];
    assert_eq!(
        member.equipment_captions(&menus)?,
        [&third_caption, &custom]
    );
    assert_eq!(member.tp_discount(&menus), member.tp_discount(&original));
    assert_eq!(
        menus.status_text()?.equipment_effects[&custom],
        "Edited discount"
    );
    emerald.properties.descriptions.push(custom.clone());
    let library = save(
        &faerie,
        &emerald,
        &Description::new("Shared discount".into(), vec![third_caption]),
    )?;
    let menus = MenuData::load(&gameplay(&library, true)?)?;
    assert_eq!(member.equipment_captions(&menus)?, [&custom, &custom]);
    assert_eq!(
        menus.status_text()?.equipment_effects[&custom],
        "Shared discount"
    );
    assert_eq!(
        MenuData::load(&retained)?.status_text()?.equipment_effects[&half_caption],
        original.status_text()?.equipment_effects[&half_caption]
    );
    let library = save(&faerie, &emerald, &Description::Text(false.into()))?;
    let tolerant = gameplay(&library, false)?;
    assert!(SessionData::load(&tolerant).is_ok());
    assert!(
        !MenuData::load(&tolerant)?
            .status_text()?
            .equipment_effects
            .contains_key(&custom)
    );
    assert!(MenuData::load(&gameplay(&library, true)?).is_err());
    Ok(())
}
