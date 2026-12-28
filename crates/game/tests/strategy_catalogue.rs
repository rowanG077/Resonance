mod common;
use anyhow::Result;
use common::gameplay;
use resonance_content::{
    library::Library,
    menu_data::MenuData,
    session::SessionData,
    strategy::{Document, Group, Lane},
};
use resonance_events::party::Party;
use resonance_game::menu::strategy::{Focus, Strategy};

#[test]
#[ignore = "requires current strategy library; metadata-only mod"]
fn named_mods_change_eligibility_lanes_defaults_and_keep_saved_preset_edits() -> Result<()> {
    let root = common::asset_root();
    let files = gameplay(&Library::open(&root, &[])?, true)?;
    let session = SessionData::load(&files)?;
    let menu = session.rules.as_ref().unwrap();
    let mut party = Party::new(&session, Default::default())?;
    party.preset_mut(&menu.strategy, 0).name = Some("Custom".into());
    let saved = serde_json::to_vec(&party)?;
    let mut doc = files
        .document::<Document>(resonance_content::strategy::PATH)?
        .clone();
    let action = doc.groups.get_mut(&Group::Action).unwrap();
    action
        .options
        .iter_mut()
        .find(|row| row.name == "attack-close")
        .unwrap()
        .name = "nearby-enemy".into();
    doc.presets[0].default.action = "nearby-enemy".into();
    doc.presets[0].default.skill_magic = "at-once".into();
    doc.presets[0].name = "Modded".into();
    doc.presets[1].name = "Defend".into();
    let lloyd = common::original::<resonance_content::characters::Entry>(1);
    let colette = common::original::<resonance_content::characters::Entry>(2);
    let raine = common::original::<resonance_content::characters::Entry>(4);
    doc.default_positions.insert(lloyd.clone(), Lane::Rear);
    doc.groups
        .get_mut(&Group::SkillMagic)
        .unwrap()
        .options
        .iter_mut()
        .find(|row| row.name == "heal")
        .unwrap()
        .characters =
        resonance_content::items::Characters::Named(vec![colette.clone(), raine.clone()]);
    let output = tempfile::tempdir()?;
    resonance_content::library::init_mod(output.path())?;
    common::write_mod(output.path(), resonance_content::strategy::PATH, &doc)?;
    let modified = gameplay(
        &Library::open_paths(&root, &[output.path().to_owned()])?,
        true,
    )?;
    let modded = MenuData::load(&modified)?;
    assert_eq!(modded.strategy.lane(&lloyd, 0), 2);
    assert_eq!(modded.strategy_presets()?[0].members[&lloyd], [1, 1, 0]);
    assert_eq!(
        modded.strategy_presets()?[0].members[&raine],
        [1, 2, 0],
        "Raine's override survives a changed default"
    );
    assert_eq!(
        serde_json::to_value(&modded.strategy.groups[1][7].characters)?,
        serde_json::to_value(resonance_content::items::Characters::Named(vec![
            colette, raine
        ]))?
    );
    assert_eq!(modded.strategy_presets()?[0].name, "Modded");
    assert_eq!(serde_json::to_vec(&party)?, saved);
    let restored: Party = serde_json::from_slice(&saved)?;
    let state = Strategy {
        focus: Focus::Presets,
        ..Default::default()
    };
    let mut expected = menu.strategy_presets()?;
    expected[0].name = "Custom".into();
    expected[1].name = "Defend".into();
    assert_eq!(state.page(&restored, &modded).presets()?, expected);
    Ok(())
}
