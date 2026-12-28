use super::*;
use crate::battle_victory::{self, document as victories};
use serde_json::json;

#[test]
fn finisher_bindings_include_training_and_victory_rewards() -> Result<()> {
    let cast: Finisher = serde_json::from_value(json!({
        "output":"battle/artes/miracle",
        "trigger":{"kind":"chance_cast","input":"battle/artes/song","one_in":16,
            "required_uses":{"battle/artes/judgment":50}}
    }))?;
    let attack: Finisher = serde_json::from_value(json!({
        "output":"battle/artes/attack",
        "trigger":{"kind":"buttons","hp_below_percent":20},
        "learn_on_victory":"battle/artes/judgment"
    }))?;
    let names = |rule: &Finisher| {
        rule.required_artes()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(&cast),
        [
            "battle/artes/miracle",
            "battle/artes/song",
            "battle/artes/judgment"
        ]
    );
    assert_eq!(
        names(&attack),
        ["battle/artes/attack", "battle/artes/judgment"]
    );
    Ok(())
}

#[test]
fn declaration_authoring_names_preserve_random_bits_and_character_identity() -> Result<()> {
    for (mask, accepted) in [(1, 1), (7, 0), (4, 4), (3, 0)] {
        let gate = battle_victory::RandomGate { mask, accepted };
        let bits = victories::RandomBits::from(gate);
        let restored = bits.prepare()?;
        for sample in 0..=u16::MAX {
            assert_eq!(gate.accepts(sample), restored.accepts(sample));
        }
    }
    for gate in [
        json!({}),
        json!({"set":[1,1]}),
        json!({"set":[1],"clear":[1]}),
        json!({"clear":[16]}),
    ] {
        assert!(
            serde_json::from_value::<victories::RandomBits>(gate)?
                .prepare()
                .is_err()
        );
    }
    let mut group: victories::NamedGroup = serde_json::from_value(
        json!({"id":1,"character":"characters/lloyd","participants":["characters/lloyd","characters/sheena"],"required_leader":"characters/sheena","voice":null,"requirements":{"conditions":[{"rank_below":{"character":"characters/sheena","rank":1}}]},"selection":{"kind":"ordinary","priority":1,"gate":{"set":[0]}}}),
    )?;
    let before = group.clone().prepare()?;
    group.character = crate::characters::Key::new("characters/hero")?;
    group.participants[0] = group.character.clone();
    let renamed = group.prepare()?;
    assert_eq!(
        before.character,
        crate::characters::Key::new("characters/lloyd")?
    );
    assert_eq!(
        renamed.character,
        crate::characters::Key::new("characters/hero")?
    );
    assert_eq!(before.required_leader, renamed.required_leader);
    assert_eq!(
        serde_json::to_value(before.selection)?,
        serde_json::to_value(renamed.selection)?
    );
    let recoil: Recoil = serde_json::from_value(
        json!({"impulses":{"1":{"horizontal":4,"vertical":10},"0":{"horizontal":0,"vertical":0}},"guard_speed":3,"suppression_distance":400,"light_vertical_scale":1.15,"heavy_vertical_scale":0.75,"guard_recovery":{"base_chance":75,"variation":4,"position_bonuses":[10,0,5,25,10,10,10]},"default_guard_recovery_bonuses":{"characters/hero":25,"characters/colette":5}}),
    )?;
    let retained = recoil.clone().prepare()?;
    assert_eq!(retained.impulses, [[0., 0.], [4., 10.]]);
    assert_eq!(
        retained.default_guard_recovery_bonuses[&crate::characters::Key::new("characters/hero")?],
        25
    );
    let mut edited = recoil;
    edited.impulses.get_mut(&1).unwrap().vertical = 20.;
    assert_eq!(edited.prepare()?.impulses[1], [4., 20.]);
    assert_eq!(retained.impulses[1], [4., 10.]);
    Ok(())
}
