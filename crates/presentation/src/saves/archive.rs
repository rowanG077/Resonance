//! Real player slots exercise the same checkpoint and party restoration as Continue.
use super::*;
use crate::menu_fixture;
use resonance_content::{characters, library::Library, session::SessionData};
use serde_json::json;
use symphonia_constants::PartyCharacterId;

fn character(id: u8) -> characters::Key {
    let name = PartyCharacterId::try_from(id)
        .unwrap()
        .resource_name()
        .unwrap();
    characters::Key::new(format!("characters/{name}")).unwrap()
}

fn fixture() -> Result<SessionData> {
    // Keep the original roster and all four gem levels active. Missing items,
    // artes and costumes take the same recovery path as uninstalled mods.
    let (_root, library) = menu_fixture::library_with_roster(character, |root| {
        let mut levels = serde_json::Map::new();
        for level in 1..=4 {
            let choices = (1..=4)
                .map(|slot| format!("ex-skills/test-{level}-{slot}"))
                .collect::<Vec<_>>();
            for key in &choices {
                menu_fixture::write(
                    root,
                    &format!("{key}/skill.jsonc"),
                    &json!({"text":{"name":key, "description":""}}),
                )?;
            }
            levels.insert(level.to_string(), json!(choices));
        }
        for owner in PartyCharacterId::ALL {
            let path = character(owner.raw()).entry_path();
            let mut entry: serde_json::Value =
                serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
            entry["ex"] = json!({"levels": levels, "compounds": []});
            menu_fixture::write(root, &path, &entry)?;
        }
        Ok(())
    })?;
    SessionData::load(menu_fixture::files(&library)?.as_ref())
}

#[test]
#[ignore = "unpack tests/save-archive/v32.zip into RESONANCE_TEST_SAVES first"]
fn load_save_archive() -> Result<()> {
    let store = Store::new(std::env::var_os("RESONANCE_TEST_SAVES").context("missing archive")?);
    let ids = store.list()?;
    // A missing file or a change to the slot naming convention must fail this test.
    assert_eq!(ids, (0..84).map(slot_id).collect::<Result<Vec<_>>>()?);

    let installed = std::env::var_os("RESONANCE_TEST_ASSETS").map(PathBuf::from);
    let resident = loading::Resident::default();
    let data = if let Some(root) = &installed {
        let library = Library::open(root, &[])?;
        *resident.files.write().unwrap() = Some(menu_fixture::files(&library)?);
        resident.save_data(root)?
    } else {
        fixture()?.into()
    };

    for id in ids {
        let bytes = store.read(&id)?;
        let save = resonance_formats::save::decode::<SceneCheckpoint>(&bytes)
            .with_context(|| format!("decoding {}", id.as_str()))?;
        let Slot::Saved {
            party,
            played_ticks,
            screenshot,
            ..
        } = preview(&save, &data).with_context(|| format!("restoring {}", id.as_str()))?
        else {
            anyhow::bail!("{} is unavailable from Continue", id.as_str())
        };
        // The archived checkpoints predate screenshot capture.
        assert!(screenshot.is_none(), "{id:?}");
        let saved = save.state;
        assert_eq!(party.formation, saved.progress().party.formation, "{id:?}");
        assert_eq!(played_ticks, saved.played_ticks(), "{id:?}");

        if let Some(root) = &installed {
            let task = loading::Pending::start(root.clone(), Some(bytes), None, &resident)?;
            let session = crate::test_support::await_preparation(&task)
                .with_context(|| format!("loading scene for {}", id.as_str()))?;
            assert_eq!(session.play_time().total(), played_ticks, "{id:?}");
            match saved {
                SceneCheckpoint::Field(field) => {
                    assert_eq!(session.field_key(), Some(&field.field), "{id:?}");
                }
                SceneCheckpoint::World(world) => {
                    let scene = session.overworld().context("expected world map")?;
                    assert_eq!(
                        scene.session.travel.state().world,
                        world.state()?.world,
                        "{id:?}"
                    );
                }
            }
        }
    }
    Ok(())
}
