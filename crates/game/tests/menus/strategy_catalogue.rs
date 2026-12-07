use super::*;
use resonance_content::strategy::{Document, Lane};

#[test]
#[ignore = "requires current strategy library; metadata-only mod"]
fn named_mods_change_eligibility_lanes_defaults_and_keep_saved_preset_edits() -> Result<()> {
    let root = common::asset_root();
    let files = gameplay(&Library::open(&root, &[])?, true)?;
    let session = SessionData::load(&files)?;
    let menu = session.rules.as_ref();
    let mut party = Party::new(&session, Default::default())?;
    party.preset_mut(&menu.strategy, 0).name = Some("Custom".into());
    let saved = serde_json::to_vec(&party)?;
    let mut doc = files
        .document::<Document>(resonance_content::strategy::PATH)?
        .clone();
    doc.groups[0][1].text["name"] = "Nearby enemy".into();
    doc.presets[0].default = [1, 1, 0];
    doc.presets[0].name = "Modded".into();
    doc.presets[1].name = "Defend".into();
    let [lloyd, colette, raine] =
        [1, 2, 4].map(common::original::<resonance_content::characters::Entry>);
    doc.default_positions.insert(lloyd.clone(), Lane::Rear);
    doc.groups[1][7].characters =
        resonance_content::items::Characters::Named(vec![colette.clone(), raine.clone()]);
    let output = common::temporary_mod()?;
    common::write_mod(output.path(), resonance_content::strategy::PATH, &doc)?;
    let modified = gameplay(
        &Library::open_paths(&root, &[output.path().to_owned()])?,
        true,
    )?;
    let modified = SessionData::load(&modified)?;
    let modded = &modified.rules;
    let presets = modded.strategy_presets()?;
    let eligible = resonance_content::items::Characters::Named(vec![colette, raine.clone()]);
    resonance_content::observe!("strategy override";
        modded.strategy_option(0, 1)?.name => "Nearby enemy";
        modded.strategy.lane(&lloyd, 0) => 2;
        presets[0].members[&lloyd] => [1, 1, 0];
        presets[0].members[&raine] => [1, 2, 0], "Raine's override survives a changed default";
        serde_json::to_value(&modded.strategy.groups[1][7])? => serde_json::to_value(eligible)?;
        presets[0].name => "Modded";
        serde_json::to_vec(&party)? => saved;
    );
    let restored: Party = serde_json::from_slice(&saved)?;
    let page = Roster::formation(&restored, &modified, false);
    let mut expected = menu.strategy_presets()?;
    expected[0].name = "Custom".into();
    expected[1].name = "Defend".into();
    assert_eq!(page.presets()?, expected);
    Ok(())
}
