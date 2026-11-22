mod common;
use anyhow::Result;
use common::gameplay;
use resonance_content::{
    characters::{Entry, Gain, Growth, GrowthKey},
    session::SessionData,
    titles::Statistic,
};
use resonance_events::party::Party;

#[test]
#[ignore = "requires current character library; only metadata mods"]
fn shared_growth_mods_preserve_fixed_range_random_draws_and_current_title_fallback() -> Result<()> {
    let files = gameplay(&common::library(), true)?;
    let original = SessionData::load(&files)?;
    let growth_key = GrowthKey::new("growth-profiles/magic-swordsman")?;
    let zelos = common::original::<Entry>(6);
    let kratos = common::original::<Entry>(9);
    let characters = files.catalogue::<Entry>()?;
    let Some(Growth::Inline(mut growth)) = characters.get(&zelos)?.growth.clone() else {
        anyhow::bail!("expected the native Zelos growth row");
    };
    growth.insert(Statistic::Hp, Gain::Fixed(80.));
    let bindings = files.document::<std::collections::BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::titles::Entry>,
    >>("bindings/titles.jsonc")?;
    let title_key = bindings[&zelos].target(1)?.clone();
    let mut title = files
        .catalogue::<resonance_content::titles::Entry>()?
        .get(&title_key)?
        .clone();
    title.growth.insert(Statistic::Hp, 4.);
    let edits = tempfile::tempdir()?;
    common::write_mod(edits.path(), &growth_key.entry_path(), &growth)?;
    for key in [&zelos, &kratos] {
        let mut character = characters.get(key)?.clone();
        character.growth = Some(Growth::Shared(growth_key.clone()));
        common::write_mod(edits.path(), &key.entry_path(), &character)?;
    }
    common::write_mod(edits.path(), &title_key.entry_path(), &title)?;
    let library = common::mod_library("growth edits", edits.path())?;
    let data = SessionData::load(&gameplay(&library, true)?)?;
    let mut party = Party::new(&data, Default::default())?;
    for (character, gain) in [(5, 84), (8, 80)] {
        let mut draws = 0;
        party
            .raise_level(&data, character, 2, None, || {
                draws += 1;
                9999
            })
            .map_err(anyhow::Error::msg)?;
        assert_eq!(draws, 7);
        assert_eq!(
            party.members[character].base_stats[0],
            original.characters[&party.members[character].character].base_stats[0] + gain
        );
    }
    let mut saved: Party = serde_json::from_slice(&serde_json::to_vec(&Party::new(
        &original,
        Default::default(),
    )?)?)?;
    saved.bind_rules(&data);
    saved.validate(&data)?;
    assert_eq!(
        saved.members[5].base_stats,
        original.characters[&saved.members[5].character].base_stats
    );
    Ok(())
}
