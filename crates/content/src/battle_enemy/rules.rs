//! Keyed enemy gameplay rules and the native projectile decoder product.
use super::*;
use crate::{
    battle_action::{self as action, EnemyActions, TargetPolicy},
    battle_profile::Profile,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variant_changes: Vec<VariantChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periodic_spell: Option<PeriodicSpell>,
    pub body_collider: crate::battle_profile::StandingCollider,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub null_motions: BTreeSet<u16>,
    pub profile: Profile<crate::sound::Key>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub weapon_visibility: BTreeMap<u8, WeaponVisibility>,
    pub actions: EnemyActions<crate::action::Key, crate::sound::Key, super::document::Key>,
    #[serde(default)]
    pub target_strategy: Option<TargetPolicy>,
    pub entry_row: EntryRow,
    #[serde(default)]
    pub guard_recovery_bonus: u8,
    #[serde(default)]
    pub presentation:
        Option<Presentation<crate::characters::Key, crate::sound::Key, super::document::Effect>>,
}

/// Cumulative adjustments for earlier statistics variants of the same enemy.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct VariantChange {
    /// Apply only to variants below this zero-based index.
    pub before_variant: u8,
    #[serde(default)]
    pub scale_delta: f32,
    #[serde(default)]
    pub hidden_bones: Vec<String>,
    /// Set these choice rows' weight and combo group to zero.
    #[serde(default)]
    pub inactive_actions: Vec<u8>,
}

/// Starting with this statistics variant, release a random support spell
/// through the secondary slot at each interval on the battle clock.
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct PeriodicSpell {
    pub from_variant: u8,
    pub interval_ticks: u32,
    pub choices: Vec<crate::arte::document::Key>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub definition: crate::battle_projectile::Projectile,
    pub hit: action::ActionHit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<crate::battle_martial::ProjectileFeedback>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{action as keyed, diagnostics::Diagnostics, library::tests::Fixture};
    use anyhow::{Context, Result};
    use serde_json::json;

    pub(crate) fn fixture() -> Result<Rules> {
        let choice = json!({"weight":100,"requirements":{"difficulty":{"start":0,"end":2}},
            "range":[0,100],"approach_range":100,"guard_chance":0,
            "execution":"battle/artes/test"});
        Ok(serde_json::from_value(json!({
            "body_collider":{"radius":35,"height":160},"entry_row":"random",
            "profile":{
                "walk_speed":1.0,"run_speed":2.0,"turn_ticks":1,"idle_ticks":1,"idle_variation":0,
                "recoil_weight":"light","species":"unknown","stagger_threshold":1,"stagger_ticks":1,"guard_reduction":0,
                "guard_pressure_limit":1,"armor":0,"center_offset":[0.0,0.0,0.0],
                "target_anchor":"center","head_anchor":{"bone":"root"},
                "shadow":null,"size":"small","death_motion":"idle","overlimit_bone":"root",
                "casting":{"base_ticks":1,"opening_clip":"walk","opening_rate":1.0,"opening_blend":0,
                    "release_clip":"walk","release_rate":1.0,"release_blend":0,"release_start":0.0}
            },
            "actions":{"rows":[choice.clone(),choice],"policy":{}}
        }))?)
    }

    fn projectile() -> Result<keyed::Projectile> {
        Ok(serde_json::from_value(json!({
            "velocity":[0.0,0.0,1.0],"motion":{},
            "contact":{"shape":{"kind":"box"},"recoil_direction":"travel","radius":1.0,"height":1.0},
            "hit":{"kind":"slash","power":"normal","element":"inherited","guard_pressure":1,
                "hitstun":1,"cooldown":1,"stun_chance":0,"stagger":0,"recoil":1}
        }))?)
    }

    fn action(member: serde_json::Value) -> serde_json::Value {
        json!({"execution":{"kind":"martial","duration":20,"recovery":1,
            "events":[[2,{"projectile":{"member":member.clone()}}],[5,{"projectile":{"member":member}}]]}})
    }

    #[test]
    fn one_projectile_edit_reaches_every_attack_use_and_roundtrips() -> Result<()> {
        use crate::{
            battle_action::{EnemyEvent, EnemyExecution},
            battle_enemy::document as enemy,
        };
        let f = Fixture::new();
        let mut entry = f.enemy("test")?;
        let key = enemy::Key::new("battle/enemies/test")?;
        let projectile_key = keyed::ProjectileKey::new("battle/projectiles/seed")?;
        let projectile = projectile()?;
        f.publish(
            "base",
            &projectile_key.entry_path(),
            serde_json::to_value(&projectile)?,
        );
        f.publish(
            "base",
            "battle/artes/test/action.jsonc",
            action(json!(projectile_key)),
        );
        let original = f.open(&[])?;
        let mut previous = original.snapshot();
        enemy::capture(&mut previous, &key, &Diagnostics::new(true), &|| false)?;
        let mut edited = projectile.clone();
        edited.velocity[2] = 42.;
        f.publish(
            "mod",
            &projectile_key.entry_path(),
            serde_json::to_value(&edited)?,
        );
        let selected = f.open(&["mod"])?;
        let mut snapshot = selected.snapshot();
        let captured = enemy::capture(&mut snapshot, &key, &Diagnostics::new(true), &|| false)?;
        assert_eq!(
            (
                captured.actions.len(),
                selected.catalogue::<keyed::Projectile>()?.len()
            ),
            (1, 1)
        );
        assert_eq!(captured.definition.actions.rows.len(), 2);
        for row in &captured.definition.actions.rows {
            let action = &captured.actions[row.execution.as_ref().context("missing action")?];
            let keyed::Execution::Martial(attack) = &action.definition.execution else {
                panic!("missing attack")
            };
            assert_eq!(
                attack.events.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
                [2, 5]
            );
            for (_, event) in &attack.events {
                let keyed::Event::Projectile { member, .. } = event else {
                    panic!("missing projectile")
                };
                assert_eq!(member, &projectile_key);
                let actual = snapshot.capture_resource(member)?;
                assert_eq!(actual.velocity[2], 42.);
                assert_eq!(actual.bindings.hit, projectile.bindings.hit);
            }
        }
        assert_eq!(previous.capture_resource(&projectile_key)?.velocity[2], 1.);

        // Native recipes use the actual admitted execution bank and keyed action adapter.
        let definition = json!({
            "velocity":projectile.velocity,"motion":projectile.motion,"contact":projectile.contact,
            "birth_effect":{"bank":0,"member":0},"ground_effect":{"bank":0,"member":0},
            "trail_effect":{"bank":0,"member":0}
        });
        let shot = json!({"definition":definition,"hit":projectile.bindings.hit});
        let contact = json!({"duration":2,"groups":[0],"shape":{"kind":"box"},
            "radius":1.0,"height":1.0,"hit":projectile.bindings.hit});
        let executions: enemy::NativeActions = serde_json::from_value(json!({"spit":{"attack":{
            "duration":20,"recovery_ticks":1,"recovery_pose":{"clip":"walk","rate":1.0,"blend":0},
            "events":[[2,{"projectile":shot.clone()}],[5,{"projectile":shot}],
                [8,{"contact":contact.clone()}],[9,{"continue_contact":contact}]]
        }}}))?;
        let native_key =
            crate::resources::Key::<enemy::NativeActions>::new("battle/native-enemy-actions/test")?;
        f.publish(
            "native",
            &native_key.entry_path(),
            serde_json::to_value(&executions)?,
        );
        f.publish("native", enemy::NATIVE_ACTIONS, json!({"1":native_key}));
        f.publish(
            "native",
            "battle/artes/native-test/action.jsonc",
            json!({
            "execution":{"kind":"native_enemy","original_enemy":1,"attack":"spit"}}),
        );
        for row in entry["rules"]["actions"]["rows"].as_array_mut().unwrap() {
            row["execution"] = "battle/artes/native-test".into();
        }
        f.publish("native", &key.entry_path(), entry);
        let mut native = f.open(&["native"])?.snapshot();
        let captured = enemy::capture(&mut native, &key, &Diagnostics::new(true), &|| false)?;
        let actual: enemy::NativeActions = native.capture_resource(&native_key)?;
        let bytes = serde_json::to_vec(&actual)?;
        let decoded: enemy::NativeActions = serde_json::from_slice(&bytes)?;
        assert_eq!(
            serde_json::to_value(decoded)?,
            serde_json::to_value(&actual)?
        );
        for row in &captured.definition.actions.rows {
            let execution = captured.actions
                [row.execution.as_ref().context("missing native action")?]
            .native_enemy
            .as_ref()
            .context("missing native execution")?;
            let EnemyExecution::Attack(attack) = execution.as_ref() else {
                panic!("missing native attack")
            };
            assert_eq!(
                attack.events.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
                [2, 5, 8, 9]
            );
            for (_, event) in &attack.events[..2] {
                let EnemyEvent::Projectile {
                    definition, hit, ..
                } = event
                else {
                    panic!("missing native projectile")
                };
                assert_eq!(definition.velocity[2], 1.);
                assert_eq!(
                    serde_json::to_value(hit)?,
                    serde_json::to_value(&projectile.bindings.hit)?
                );
            }
            for (index, (_, event)) in attack.events[2..].iter().enumerate() {
                let contact = match (index, event) {
                    (0, EnemyEvent::Contact(contact))
                    | (1, EnemyEvent::ContinueContact(contact)) => contact,
                    _ => panic!("missing ordered native contact"),
                };
                assert_eq!(contact.duration, 2);
                assert_eq!(
                    serde_json::to_value(contact.hit)?,
                    serde_json::to_value(&projectile.bindings.hit)?
                );
            }
        }
        Ok(())
    }

    #[test]
    fn undefined_names_and_inline_projectile_copies_are_rejected() -> Result<()> {
        let f = Fixture::new();
        f.enemy("test")?;
        f.publish(
            "base",
            "battle/artes/test/action.jsonc",
            action(json!("battle/projectiles/missing")),
        );
        assert!(format!("{:#}", f.open(&[]).unwrap_err()).contains("battle/projectiles/missing"));
        // Authorable actions reference actual projectile owners; native inline payloads
        // are exercised above through NativeActions, not the removed local-name DTO.
        f.publish(
            "base",
            "battle/artes/test/action.jsonc",
            action(serde_json::to_value(projectile()?)?),
        );
        assert!(f.open(&[]).is_err());
        let first = keyed::ProjectileKey::new("battle/projectiles/first")?;
        let second = keyed::ProjectileKey::new("battle/projectiles/second")?;
        let mut shot = projectile()?;
        let publish = |key: &keyed::ProjectileKey, doc: &keyed::Projectile| -> Result<()> {
            f.publish("base", &key.entry_path(), serde_json::to_value(doc)?);
            Ok(())
        };
        f.publish(
            "base",
            "battle/artes/test/action.jsonc",
            action(json!(first)),
        );
        publish(&second, &shot)?;
        shot.bindings.rebound = Some(second.clone());
        publish(&first, &shot)?;
        let library = f.open(&[])?;
        let chain = keyed::Projectile::rebound_chain(library.catalogue()?, &first)?;
        assert_eq!(
            chain.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            [&first, &second]
        );
        shot.bindings.rebound = Some(first);
        publish(&second, &shot)?;
        let mut snapshot = f.open(&[])?.snapshot();
        let action = keyed::Key::new("battle/artes/test")?;
        let error = keyed::capture(&mut snapshot, &action, &|| false)
            .err()
            .context("cyclic projectile was captured")?;
        assert!(format!("{error:#}").contains("cyclic projectile rebound"));
        Ok(())
    }
}
