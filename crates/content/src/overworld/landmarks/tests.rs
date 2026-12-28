use super::*;
use crate::library::{DESCRIPTOR, Descriptor, GAME, Library, VERSION};
use serde_json::{Value, json};
use std::path::Path;

fn documents() -> [(&'static str, Value); 3] {
    [
        (
            "world/locations/second",
            json!({"world":"sylvarant","order":0,"name":"Second","position":[100.,200.],"height":0.,"radius":40.,"marker":"field_point",
         "reward_item":"items/reward","required_character":"characters/genis","guidepost":{"region":"Test region","discovery_flag":901,"unlock_flags":[902]}}),
        ),
        (
            "world/locations/first",
            json!({"world":"sylvarant","order":1,"name":"First","position":[100.,200.],"radius":50.,"marker":{"model":"world/models/marker"}}),
        ),
        (
            "world/locations/other",
            json!({"world":"tethe_alla","order":0,"name":"Other world","position":[300.,400.],"radius":60.}),
        ),
    ]
}

fn write(root: &Path, path: &str, value: &Value) -> Result<()> {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(path, serde_json::to_vec(value)?)?;
    Ok(())
}

fn fixture(root: &Path) -> Result<()> {
    write(
        root,
        DESCRIPTOR,
        &serde_json::to_value(Descriptor {
            version: VERSION,
            game: GAME.into(),
        })?,
    )?;
    for name in ["reward", "replacement"] {
        write(
            root,
            &format!("items/{name}/item.jsonc"),
            &json!({"category":"unclassified"}),
        )?;
    }
    for name in ["genis", "colette"] {
        write(
            root,
            &format!("characters/{name}/character.jsonc"),
            &json!({"name":name}),
        )?;
    }
    write(
        root,
        "world/models/marker/model.jsonc",
        &json!({"parts":[{"mesh":"world/marker.glb"}]}),
    )?;
    for (owner, value) in documents() {
        write(root, &format!("{owner}/location.jsonc"), &value)?;
    }
    Ok(())
}

#[test]
fn locations_own_their_rewards_characters_and_guideposts_without_padding() -> Result<()> {
    let root = tempfile::tempdir()?;
    fixture(root.path())?;
    let library = Library::open(root.path(), &[])?;
    let data = Landmarks::from_catalogue(library.catalogue::<Landmark>()?)?;
    data.validate()?;
    assert_eq!(
        data.worlds[0]
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["Second", "First"]
    );
    assert_eq!(
        data.worlds[0][0].required_character,
        Some(crate::characters::Key::new("characters/genis")?)
    );
    assert_eq!(
        data.worlds[0][0].reward_item,
        Some(crate::items::Key::new("items/reward")?)
    );
    assert_eq!(data.worlds[0][0].height, Some(0.));
    assert_eq!(data.worlds[0][1].height, None);
    assert_eq!(data.worlds[0][0].map_point(), [0, 1]);
    assert_eq!(
        data.worlds[0][0]
            .guidepost
            .as_ref()
            .unwrap()
            .flags()
            .collect::<Vec<_>>(),
        [901, 902]
    );
    assert_eq!(
        data.worlds[0][1].marker,
        Marker::Model(super::super::document::ModelKey::new(
            "world/models/marker"
        )?)
    );
    assert_eq!(data.worlds[1][0].interaction, Interaction::Active);
    assert_eq!(data.worlds[1][0].marker, Marker::None);
    for (owner, value) in documents() {
        assert_eq!(
            serde_json::to_value(library.catalogue::<Landmark>()?.get(&Key::new(owner)?)?)?,
            value
        );
    }
    let source = documents()[0].1.clone();
    for (field, value) in [
        ("required_character", json!(3)),
        ("required_character", json!("unknown")),
        ("id", json!(1)),
        ("worlds", json!([])),
        ("item_rewards", json!({})),
    ] {
        let mut invalid = source.clone();
        invalid[field] = value;
        assert!(
            serde_json::from_value::<Landmark>(invalid).is_err(),
            "{field}"
        );
    }
    for (field, value) in [("discovery_flag", json!(0)), ("name_id", json!(1))] {
        let mut invalid = source.clone();
        invalid["guidepost"][field] = value;
        assert!(
            serde_json::from_value::<Landmark>(invalid).is_err(),
            "{field}"
        );
    }
    let mut invalid = source;
    invalid["marker"] = json!({"kind":"model","id":11});
    assert!(serde_json::from_value::<Landmark>(invalid).is_err());
    let mut duplicate = data.clone();
    duplicate.worlds[0][0].key = duplicate.worlds[0][1].key.clone();
    assert!(duplicate.validate().is_err());
    let mut wrong_world = data;
    wrong_world.worlds[1][0].world = World::Sylvarant;
    assert!(wrong_world.validate().is_err());
    Ok(())
}

#[test]
fn location_mod_edits_remain_local() -> Result<()> {
    let root = tempfile::tempdir()?;
    let base = root.path().join("base");
    let modified = root.path().join("mod");
    crate::library::init_mod(&modified)?;
    fixture(&base)?;
    let original = Library::open(&base, &[])?;
    let before = Landmarks::from_catalogue(original.catalogue::<Landmark>()?)?;
    let (owner, mut edit) = documents()[0].clone();
    edit["reward_item"] = "items/replacement".into();
    edit["required_character"] = "characters/colette".into();
    edit["guidepost"]["unlock_flags"] = json!([903, 904]);
    edit["flight_floor"] = json!({"margin":50.,"height":1000.});
    write(&modified, &format!("{owner}/location.jsonc"), &edit)?;
    let layered = Library::open_paths(&base, &[modified])?;
    let after = Landmarks::from_catalogue(layered.catalogue::<Landmark>()?)?;
    after.validate()?;
    assert_eq!(
        after.worlds[0][0].reward_item,
        Some(crate::items::Key::new("items/replacement")?)
    );
    assert_eq!(
        after.worlds[0][0].flight_floor,
        Some(FlightFloor {
            margin: 50.,
            height: 1000.,
            active_only: true
        })
    );
    assert!(before.worlds[0][0].flight_floor.is_none());
    assert_eq!(
        after.worlds[0][0].required_character,
        Some(crate::characters::Key::new("characters/colette")?)
    );
    assert_eq!(
        after.worlds[0][0]
            .guidepost
            .as_ref()
            .unwrap()
            .flags()
            .collect::<Vec<_>>(),
        [901, 903, 904]
    );
    assert_eq!(after.worlds[0][1], before.worlds[0][1]);
    assert_eq!(after.worlds[1], before.worlds[1]);
    assert_eq!(
        original
            .catalogue::<Landmark>()?
            .get(&Key::new(owner)?)?
            .reward_item,
        Some(crate::items::Key::new("items/reward")?)
    );
    Ok(())
}
