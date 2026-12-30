use super::*;
use resonance_content::session::SessionData;
use serde_json::json;

use crate::menu_fixture;
use menu_fixture::{character, item};
fn costume(owner: u8, variant: u8) -> resonance_content::costumes::Key {
    resonance_content::costumes::Key::new(format!("costumes/test-{owner}-alternate-{variant}"))
        .unwrap()
}
fn party() -> Result<(Party, SessionData)> {
    let (_root, library) = menu_fixture::library_with(|root| {
        menu_fixture::write(
            root,
            "battle/party/fixture/party.jsonc",
            &json!({"parts":[{"mesh":"body.glb"}],"victory":{"file":"victory.jsonc","costume":"test"}}),
        )?;
        for (owner, variant) in [(1, 1), (1, 2), (2, 2), (7, 3)] {
            let mut outfit = json!({"character":character(owner)});
            if owner != 2 {
                outfit["battle"] = "battle/party/fixture".into();
            }
            menu_fixture::write(root, &costume(owner, variant).entry_path(), &outfit)?;
        }
        let path = character(7).entry_path();
        let mut presea: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join(&path))?)?;
        presea["title_carry_reset_costume"] = json!(costume(7, 3));
        menu_fixture::write(root, &path, &presea)?;
        for (id, category) in [
            (2, "shield"),
            (3, "armor"),
            (4, "dual_blades"),
            (5, "dual_blades"),
        ] {
            let path = root.join(item(id).entry_path());
            let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
            value["category"] = category.into();
            std::fs::write(path, serde_json::to_vec(&value)?)?;
        }
        Ok(())
    })?;
    let data = SessionData::load(menu_fixture::files(&library)?.as_ref())?;
    Ok((Party::new(&data, Default::default())?, data))
}

#[test]
fn only_equipped_visual_items_and_selected_costumes_are_retained() -> Result<()> {
    let (mut party, data) = party()?;
    party.formation = vec![character(1), character(6)];
    party.members[0].costume = costume(1, 1);
    party.members[0].equipment[0] = Some(item(1));
    party.members[0].equipment[5] = Some(item(3)); // Body armour is not a carried shield.
    party.members[1].costume = costume(2, 2); // No battle override to load.
    party.members[1].equipment[0] = Some(item(4));
    party.members[5].equipment[5] = Some(item(2));
    party.items.insert(item(5), 1); // Owning an item does not warm it.
    assert_eq!(
        selected(
            &party,
            &data,
            party.members.iter().map(|member| &member.character)
        )?,
        [
            Key::Costume(character(1), costume(1, 1)),
            Key::Costume(character(7), costume(7, 3)),
            Key::Equipment(item(1)),
            Key::Equipment(item(2)),
            Key::Equipment(item(4)),
        ]
        .into()
    );
    assert_eq!(
        selected(&party, &data, party.formation.iter())?,
        [
            Key::Costume(character(1), costume(1, 1)),
            Key::Equipment(item(1)),
            Key::Equipment(item(2)),
        ]
        .into()
    );
    party.members[0].costume = costume(1, 2);
    party.members[0].equipment[0] = Some(item(5));
    let next = selected(
        &party,
        &data,
        party.members.iter().map(|member| &member.character),
    )?;
    assert!(!next.contains(&Key::Costume(character(1), costume(1, 1))));
    assert!(next.contains(&Key::Equipment(item(1)))); // Reserve members still equip it.
    assert!(next.contains(&Key::Costume(character(1), costume(1, 2))));
    assert!(next.contains(&Key::Equipment(item(5))));
    for equipment in party
        .members
        .iter_mut()
        .flat_map(|member| &mut member.equipment)
    {
        if equipment.as_ref() == Some(&item(1)) {
            *equipment = None;
        }
    }
    let next = selected(
        &party,
        &data,
        party.members.iter().map(|member| &member.character),
    )?;
    assert!(!next.contains(&Key::Equipment(item(1))));
    assert!(next.contains(&Key::Equipment(item(5))));
    Ok(())
}

#[test]
fn admission_preserves_the_in_flight_job_and_reports_only_required_failures() -> Result<()> {
    let key = Key::Costume(character(1), costume(1, 1));
    let (release, held) = std::sync::mpsc::channel();
    let task = Task::spawn("held selected costume", move |_| -> Result<Prepared> {
        held.recv()?;
        anyhow::bail!("injected costume failure")
    })?;
    let mut state = Selected {
        pending: Some(Pending::Cpu {
            key: key.clone(),
            task,
        }),
        ..Default::default()
    };
    state
        .failed
        .insert(Key::Equipment(item(99)), "unused broken equipment".into());
    let required = BTreeSet::from([key.clone()]);
    for _ in 0..3 {
        assert!(!state.ready(&required)?);
        assert!(
            matches!(&state.pending, Some(Pending::Cpu { key: pending, task }) if *pending == key && !task.cancelled.load(Ordering::Relaxed))
        );
    }
    assert!(state.ready(&BTreeSet::new())?);
    // A required failure cannot hide behind an earlier still-pending costume.
    state.failed.insert(
        Key::Equipment(item(1)),
        "selected shield failed to upload".into(),
    );
    let error = state
        .ready(&[key.clone(), Key::Equipment(item(1))].into())
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("selected shield failed to upload")
    );
    release.send(())?;
    Ok(())
}
