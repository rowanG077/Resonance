//! Keyed enemy gameplay rules and the native projectile decoder product.
use super::*;
use crate::{
    battle_action::{self as action, EnemyActions, TargetPolicy},
    battle_profile::Profile,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[symphonia_script::asset(omit_none, strict)]
pub struct Rules {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variant_changes: Vec<VariantChange>,
    pub periodic_spell: Option<PeriodicSpell>,
    pub body_collider: crate::battle_profile::StandingCollider,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub null_motions: BTreeSet<u16>,
    pub profile: Profile<crate::sound::Key>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub weapon_visibility: BTreeMap<u8, WeaponVisibility>,
    pub actions: EnemyActions<Execution, crate::sound::Key, super::document::Key>,
    #[serde(default)]
    pub target_strategy: Option<TargetPolicy>,
    pub entry_row: EntryRow,
    #[serde(default)]
    pub guard_recovery_bonus: u8,
    #[serde(default)]
    pub presentation:
        Option<Presentation<crate::characters::Key, crate::sound::Key, super::document::Effect>>,
}

/// Direct actions supply their own track. Spells follow an arte's current action,
/// using its release and default TP cost. The enemy row still chooses the target.
#[symphonia_script::asset]
#[serde(untagged, deny_unknown_fields)]
pub enum Execution {
    Action(crate::action::Key),
    Spell { spell: crate::arte::document::Key },
}

impl Execution {
    pub fn action(&self) -> Option<&crate::action::Key> {
        match self {
            Self::Action(key) => Some(key),
            Self::Spell { .. } => None,
        }
    }

    pub fn spell(&self) -> Option<&crate::arte::document::Key> {
        match self {
            Self::Spell { spell } => Some(spell),
            Self::Action(_) => None,
        }
    }

    pub fn resolve<'a>(
        &'a self,
        catalogue: &'a crate::arte::Catalogue,
    ) -> anyhow::Result<&'a crate::action::Key> {
        match self {
            Self::Action(key) => Ok(key),
            Self::Spell { spell } => Ok(&catalogue.entries().get(spell)?.action),
        }
    }
}

impl Rules {
    pub fn spells(&self) -> impl Iterator<Item = &crate::arte::document::Key> {
        self.periodic_spell
            .iter()
            .flat_map(|spell| &spell.choices)
            .chain(
                self.actions
                    .rows
                    .iter()
                    .filter_map(|row| row.execution.as_ref()?.spell()),
            )
    }
}

/// Cumulative adjustments for earlier statistics variants of the same enemy.
#[symphonia_script::asset]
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
#[symphonia_script::asset]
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
        f.enemy("test")?;
        let key = enemy::Key::new("battle/enemies/test")?;
        let projectile_key = keyed::ProjectileKey::new("battle/projectiles/seed")?;
        let projectile = projectile()?;
        f.publish(
            "base",
            &projectile_key.entry_path(),
            serde_json::to_value(&projectile)?,
        );
        let action_key = keyed::Key::new("battle/artes/test")?;
        let unused = keyed::Key::new("battle/artes/earlier")?;
        for id in [&unused, &action_key] {
            f.publish("base", &id.entry_path(), action(json!(projectile_key)));
        }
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
        // A selected view has dense local handles and shares the original definition.
        let all = selected.catalogue::<keyed::Definition>()?;
        let subset = captured
            .actions
            .select([action_key.clone(), action_key.clone()])?;
        assert_eq!(subset.len(), 1);
        assert_eq!(subset.key(0)?, &action_key);
        assert!(subset.entry(1).is_err());
        assert!(subset.select([unused]).is_err());
        assert!(std::ptr::eq(
            subset.get(&action_key)?,
            all.get(&action_key)?
        ));
        assert_eq!(
            (
                captured.actions.len(),
                selected.catalogue::<keyed::Projectile>()?.len()
            ),
            (1, 1)
        );
        assert_eq!(captured.definition.actions.rows.len(), 2);
        for row in &captured.definition.actions.rows {
            let action = captured.actions.get(
                row.execution
                    .as_ref()
                    .and_then(Execution::action)
                    .context("missing action")?,
            )?;
            let keyed::Execution::Martial(attack) = &action.execution else {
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

        // A single action override replaces the execution for both enemy rows.
        let definition = json!({
            "velocity":projectile.velocity,"motion":projectile.motion,"contact":projectile.contact,
            "birth_effect":{"bank":0,"member":0},"ground_effect":{"bank":0,"member":0},
            "trail_effect":{"bank":0,"member":0}
        });
        let shot = json!({"definition":definition,"hit":projectile.bindings.hit});
        let contact = json!({"duration":2,"groups":[0],"shape":{"kind":"box"},
            "radius":1.0,"height":1.0,"hit":projectile.bindings.hit});
        let track = json!({"attack":{
            "duration":20,"recovery_ticks":1,"recovery_pose":{"clip":"walk","rate":1.0,"blend":0},
            "events":[[2,{"projectile":shot.clone()}],[5,{"projectile":shot}],
                [8,{"contact":contact.clone()}],[9,{"continue_contact":contact}]]
        }});
        f.publish(
            "override",
            &action_key.entry_path(),
            json!({"execution":{"kind":"enemy","track":track}}),
        );
        let mut replaced = f.open(&["override"])?.snapshot();
        let captured = enemy::capture(&mut replaced, &key, &Diagnostics::new(true), &|| false)?;
        assert_eq!(captured.actions.len(), 1);
        assert!(snapshot.capture_resource(&action_key)?.enemy().is_none());
        let actual = replaced.capture_resource(&action_key)?;
        let bytes = serde_json::to_vec(&actual)?;
        let decoded: keyed::Definition = serde_json::from_slice(&bytes)?;
        assert_eq!(
            serde_json::to_value(decoded)?,
            serde_json::to_value(&actual)?
        );
        for row in &captured.definition.actions.rows {
            let execution = captured
                .actions
                .get(
                    row.execution
                        .as_ref()
                        .and_then(Execution::action)
                        .context("missing enemy action")?,
                )?
                .enemy()
                .context("missing enemy track")?;
            let EnemyExecution::Attack(attack) = execution else {
                panic!("missing enemy attack")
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
                    panic!("missing enemy projectile")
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
                    _ => panic!("missing ordered enemy contact"),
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
    fn physical_tracks_own_their_callbacks_and_require_named_artes() -> Result<()> {
        use crate::{battle_voice::Sound, resources::Resource};
        let mut document = json!({"execution":{"kind":"enemy","track":{"physical":{
            "callbacks":{"arte":"battle/artes/finisher",
                "callback_hits":{"1":{"kind":"slash","power":"normal","sound":17}}},
            "attack":{"duration":20,"recovery_ticks":1,"recovery_pose":{"clip":"idle"},
                "events":[[0,{"sound":8}],[0,{"release_spell":{
                    "technique":"battle/artes/cure","slot":"primary"}}]]}
        }}}});
        let action: keyed::Definition = serde_json::from_slice(&serde_json::to_vec(&document)?)?;
        action.validate()?;
        let track = action.enemy().context("missing physical track")?;
        assert_eq!(
            track.sounds(),
            BTreeSet::from([Sound::Cue(8), Sound::Cue(17)])
        );
        let f = Fixture::new();
        f.publish("base", "battle/artes/test/action.jsonc", document.clone());
        let error = format!("{:#}", f.open(&[]).unwrap_err());
        assert!(
            error.contains("battle/artes/finisher") || error.contains("battle/artes/cure"),
            "{error}"
        );

        document["execution"]["track"]["physical"]["attack"]["events"][0][0] = 3.into();
        let unsorted: keyed::Definition = serde_json::from_value(document)?;
        assert!(unsorted.validate().is_err());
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
        // Martial events require named projectiles even though enemy tracks embed them.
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
