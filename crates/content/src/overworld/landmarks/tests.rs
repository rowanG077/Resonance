use super::*;
use crate::library::tests::Fixture;
use serde_json::{Value, json};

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

fn fixture() -> Fixture {
    let f = Fixture::new();
    crate::check::install! { f, "base";
        "items/reward/item.jsonc" => json {"category":"unclassified"};
        "items/replacement/item.jsonc" => json {"category":"unclassified"};
        "characters/genis/character.jsonc" => json {"name":"genis"};
        "characters/colette/character.jsonc" => json {"name":"colette"};
        "world/models/marker/model.jsonc" => json {"parts":[{"mesh":"world/marker.glb"}]};
    }
    for (owner, value) in documents() {
        f.base(&format!("{owner}/location.jsonc"), value);
    }
    f
}

fn verify_location(
    location: &Landmark,
    character: &str,
    reward: &str,
    flags: &[u16],
) -> Result<()> {
    crate::observe!("landmark prerequisites and rewards";
        location.required_character => Some(crate::characters::Key::new(character)?);
        location.reward_item => Some(crate::items::Key::new(reward)?);
    );
    let post = location.guidepost.as_ref().unwrap();
    assert_eq!(post.flags().collect::<Vec<_>>(), flags);
    Ok(())
}

crate::scenarios! {
    setup { let f = fixture(); }

    locations_own_their_rewards_characters_and_guideposts_without_padding {
        let library = f.open(&[])?;
        let data = Landmarks::from_catalogue(library.catalogue::<Landmark>()?)?;
        data.validate()?;
        assert_eq!(
            data.worlds[0]
                .iter()
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["Second", "First"]
        );
        verify_location(
            &data.worlds[0][0],
            "characters/genis",
            "items/reward",
            &[901, 902],
        )?;
        crate::observe!("landmark positions and markers";
            data.worlds[0][0].height => Some(0.);
            data.worlds[0][1].height => None;
            data.worlds[0][0].map_point() => [0, 1];
            data.worlds[0][1].marker => Marker::Model(super::super::document::ModelKey::new("world/models/marker")?);
            data.worlds[1][0].interaction => Interaction::Active;
            data.worlds[1][0].marker => Marker::None;
        );
        for (owner, value) in documents() {
            assert_eq!(
                serde_json::to_value(library.entry(&Key::new(owner)?)?)?,
                value
            );
        }
        crate::check::reject_changes::<Landmark>(
            &documents()[0].1,
            [
                ("/required_character", json!(3)),
                ("/required_character", json!("unknown")),
                ("/id", json!(1)),
                ("/worlds", json!([])),
                ("/item_rewards", json!({})),
                ("/guidepost/discovery_flag", json!(0)),
                ("/guidepost/name_id", json!(1)),
                ("/marker", json!({"kind":"model","id":11})),
            ],
        );
        let mut duplicate = data.clone();
        duplicate.worlds[0][0].key = duplicate.worlds[0][1].key.clone();
        assert!(duplicate.validate().is_err());
        let mut wrong_world = data;
        wrong_world.worlds[1][0].world = World::Sylvarant;
    } => [wrong_world.validate().is_err()];

    location_mod_edits_remain_local {
        let mods = f.packages(["mod"])?;
        let original = f.open(&[])?;
        let before = Landmarks::from_catalogue(original.catalogue::<Landmark>()?)?;
        let (owner, mut edit) = documents()[0].clone();
        edit["reward_item"] = "items/replacement".into();
        edit["required_character"] = "characters/colette".into();
        edit["guidepost"]["unlock_flags"] = json!([903, 904]);
        edit["flight_floor"] = json!({"margin":50.,"height":1000.});
        f.publish("mod", &format!("{owner}/location.jsonc"), edit);
        let layered = f.open_packages(&mods)?;
        let after = Landmarks::from_catalogue(layered.catalogue::<Landmark>()?)?;
        after.validate()?;
        verify_location(
            &after.worlds[0][0],
            "characters/colette",
            "items/replacement",
            &[901, 903, 904],
        )?;
        assert_eq!(
            after.worlds[0][0].flight_floor,
            Some(FlightFloor {
                margin: 50.,
                height: 1000.,
                active_only: true
            })
        );
        assert!(before.worlds[0][0].flight_floor.is_none());
        assert_eq!(after.worlds[0][1], before.worlds[0][1]);
        assert_eq!(after.worlds[1], before.worlds[1]);
        assert_eq!(
            original
                .catalogue::<Landmark>()?
                .get(&Key::new(owner)?)?
                .reward_item,
            Some(crate::items::Key::new("items/reward")?)
        );
    }
}
