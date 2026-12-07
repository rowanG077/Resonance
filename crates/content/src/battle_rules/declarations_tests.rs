use super::*;
use crate::battle_victory::{Group, RandomGate, SelectionRule};
use crate::observe;
use serde_json::json;

#[test]
fn finisher_bindings_include_training_and_victory_rewards() -> Result<()> {
    let cast = json!({
        "output":"battle/artes/miracle",
        "trigger":{"cast":{"input":"battle/artes/song","payment":{"chance":{"one_in":16}},
            "required_uses":{"battle/artes/judgment":50}}}
    });
    let attack = json!({
        "output":"battle/artes/attack",
        "trigger":{"buttons":{"hp_below_percent":20}},
        "learn_on_victory":"battle/artes/judgment"
    });
    let judgment = "battle/artes/judgment";
    for (document, expected) in [
        (
            cast,
            &["battle/artes/miracle", "battle/artes/song", judgment][..],
        ),
        (attack, &["battle/artes/attack", judgment]),
    ] {
        let rule: Finisher = serde_json::from_value(document)?;
        let names: Vec<_> = rule.required_artes().map(|key| key.as_str()).collect();
        assert_eq!(names, expected);
    }
    Ok(())
}

#[test]
fn declaration_authoring_names_preserve_random_bits_and_character_identity() -> Result<()> {
    for (mask, accepted) in [(1, 1), (7, 0), (4, 4), (3, 0)] {
        let gate = RandomGate { mask, accepted };
        let restored: RandomGate = serde_json::from_value(serde_json::to_value(gate)?)?;
        for sample in 0..=u16::MAX {
            assert_eq!(sample & mask == accepted, restored.accepts(sample));
        }
    }
    for value in [
        json!({}),
        json!({"mask": 0, "accepted": 0}),
        json!({"mask": 1, "accepted": 2}),
        json!({"mask": 65536, "accepted": 0}),
    ] {
        let rule = json!({"kind":"ordinary", "priority":1, "gate":value});
        let admitted = serde_json::from_value::<SelectionRule>(rule)
            .is_ok_and(|selection| selection.validate().is_ok());
        assert!(!admitted, "{value}");
    }
    let before: Group = serde_json::from_value(json!({
        "id": 1, "character": "characters/lloyd",
        "participants": ["characters/lloyd", "characters/sheena"],
        "required_leader": "characters/sheena", "voice": null,
        "requirements": {"conditions": [{"rank_below": {"character":"characters/sheena", "rank":1}}]},
        "selection": {"kind":"ordinary", "priority":1, "gate":{"mask":1,"accepted":1}}
    }))?;
    before.validate()?;
    let mut renamed = before.clone();
    renamed.character = crate::characters::Key::new("characters/hero")?;
    renamed.participants[0] = renamed.character.clone();
    renamed.validate()?;
    observe!(
        before.character => crate::characters::Key::new("characters/lloyd")?,
        renamed.character => crate::characters::Key::new("characters/hero")?,
        before.required_leader => renamed.required_leader,
        serde_json::to_value(before.selection)? => serde_json::to_value(renamed.selection)?,
    );
    let source = json!({
        "impulses": [[0, 0], [4, 10]], "guard_speed": 3, "suppression_distance": 400,
        "light_vertical_scale": 1.15, "heavy_vertical_scale": 0.75,
        "guard_recovery": {"base_chance":75, "variation":4, "position_bonuses":[10,0,5,25,10,10,10]},
        "default_guard_recovery_bonuses":{"characters/hero":25,"characters/colette":5}
    });
    let retained: recoil::Table = serde_json::from_value(source.clone())?;
    let mut edited = retained.clone();
    edited.impulses[1][1] = 20.;
    let hero = crate::characters::Key::new("characters/hero")?;
    observe!("recoil request ordering";
        retained.impulses => [[0., 0.], [4., 10.]];
        retained.default_guard_recovery_bonuses[&hero] => 25;
        edited.impulses[1] => [4., 20.];
    );
    for count in [0, 256, 257] {
        let mut row = source.clone();
        row["impulses"] = json!(vec![[0, 0]; count]);
        assert_eq!(
            serde_json::from_value::<recoil::Table>(row).is_ok(),
            count == 256
        );
    }
    Ok(())
}
