//! Ordered title awards over the same key-based party and item rules.
use super::Title;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct TitleAwardRules {
    pub levels: Vec<LevelTitleAward>,
    pub combos: Vec<ComboTitleAward>,
    pub equipment: Vec<EquipmentTitleAward>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct LevelTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub minimum: u8,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ComboTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub minimum: u16,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EquipmentTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub requirements: Vec<EquipmentRequirement>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EquipmentRequirement {
    pub slots: Vec<crate::titles::Slot>,
    pub items: Vec<crate::items::Key>,
}
impl EquipmentTitleAward {
    pub fn matches(&self, equipment: &[Option<crate::items::Key>; 6]) -> bool {
        self.requirements.iter().all(|requirement| {
            requirement.slots.iter().any(|slot| {
                equipment
                    .get(*slot as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|item| requirement.items.contains(item))
            })
        })
    }
}
impl TitleAwardRules {
    pub fn validate(
        &self,
        titles: &BTreeMap<crate::titles::Key, Title>,
        items: &super::MenuItems,
    ) -> Result<()> {
        let mut awarded = BTreeSet::new();
        for (owner, key) in self
            .levels
            .iter()
            .map(|rule| (&rule.character, &rule.title))
            .chain(
                self.combos
                    .iter()
                    .map(|rule| (&rule.character, &rule.title)),
            )
            .chain(
                self.equipment
                    .iter()
                    .map(|rule| (&rule.character, &rule.title)),
            )
        {
            ensure!(
                titles
                    .get(key)
                    .is_some_and(|title| &title.character == owner),
                "invalid title award owner {owner}: {key}"
            );
            ensure!(awarded.insert(key), "duplicate title award {key}");
        }
        ensure!(
            self.levels
                .iter()
                .all(|rule| (1..=250).contains(&rule.minimum))
                && self.combos.iter().all(|rule| rule.minimum > 0),
            "invalid title threshold"
        );
        for rule in &self.equipment {
            ensure!(
                !rule.requirements.is_empty(),
                "empty title equipment requirements"
            );
            let mut used_slots = BTreeSet::new();
            for requirement in &rule.requirements {
                ensure!(
                    !requirement.slots.is_empty()
                        && requirement.slots.iter().all(|slot| used_slots.insert(slot)),
                    "invalid or repeated equipment slot"
                );
                let mut seen = BTreeSet::new();
                ensure!(
                    !requirement.items.is_empty()
                        && requirement
                            .items
                            .iter()
                            .all(|key| items.contains_key(key) && seen.insert(key)),
                    "invalid or repeated equipment item"
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::titles::Slot;
    fn owner(name: &str) -> crate::characters::Key {
        crate::characters::Key::new(format!("characters/{name}")).unwrap()
    }
    fn item(number: u8) -> crate::items::Key {
        crate::items::Key::new(format!("items/item-{number}")).unwrap()
    }
    fn title(name: &str) -> crate::titles::Key {
        crate::titles::Key::new(format!("titles/{name}")).unwrap()
    }
    fn items() -> Result<crate::menu_data::MenuItems> {
        let fixture = crate::library::tests::Fixture::new();
        for number in 2..=4 {
            fixture.publish(
                "base",
                &item(number).entry_path(),
                serde_json::json!({"category":"gel"}),
            );
        }
        Ok(crate::items::load(&fixture.files(crate::diagnostics::Diagnostics::new(true))?)?.menu)
    }

    #[test]
    fn equipment_rules_validate_references_and_any_slot_alternatives() -> Result<()> {
        let titles = [(
            title("sheena/test"),
            Title {
                character: owner("sheena"),
                order: 0,
                growth: [0; 7],
                costume: None,
            },
        )]
        .into();
        let items = items()?;
        let mut rules = TitleAwardRules {
            equipment: vec![EquipmentTitleAward {
                character: owner("sheena"),
                title: title("sheena/test"),
                requirements: vec![
                    EquipmentRequirement {
                        slots: vec![Slot::Accessory1, Slot::Accessory2],
                        items: vec![item(2)],
                    },
                    EquipmentRequirement {
                        slots: vec![Slot::Arm],
                        items: vec![item(3), item(4)],
                    },
                ],
            }],
            ..Default::default()
        };
        rules.validate(&titles, &items)?;
        let equipment = |values: [u8; 6]| values.map(|id| (id != 0).then(|| item(id)));
        let rule = &rules.equipment[0];
        assert!(rule.matches(&equipment([0, 0, 0, 2, 0, 3])));
        assert!(rule.matches(&equipment([0, 0, 0, 0, 2, 4])));
        assert!(!rule.matches(&equipment([2, 0, 0, 0, 0, 3])));
        assert!(!rule.matches(&equipment([0, 0, 0, 2, 0, 2])));
        let mut missing = items.clone();
        missing.shift_remove(&item(4));
        assert!(rules.validate(&titles, &missing).is_err());
        for slots in [
            vec![],
            vec![Slot::Accessory1, Slot::Accessory1],
            vec![Slot::Arm],
        ] {
            let mut changed = rules.clone();
            changed.equipment[0].requirements[0].slots = slots;
            assert!(changed.validate(&titles, &items).is_err());
        }
        assert!(
            serde_json::from_value::<EquipmentRequirement>(
                serde_json::json!({"slots":["not-a-slot"],"items":[item(2)]})
            )
            .is_err()
        );
        for choices in [vec![], vec![item(0)], vec![item(5)], vec![item(2), item(2)]] {
            let mut changed = rules.clone();
            changed.equipment[0].requirements[0].items = choices;
            assert!(changed.validate(&titles, &items).is_err());
        }
        rules.equipment[0].requirements.clear();
        assert!(rules.validate(&titles, &items).is_err());
        Ok(())
    }

    #[test]
    fn invalid_awards_are_rejected_before_play() -> Result<()> {
        let titles = [(
            title("lloyd/test"),
            Title {
                character: owner("lloyd"),
                order: 0,
                growth: [0; 7],
                costume: None,
            },
        )]
        .into();
        let items = items()?;
        let original = LevelTitleAward {
            character: owner("lloyd"),
            title: title("lloyd/test"),
            minimum: 20,
        };
        let mut rules = TitleAwardRules {
            levels: vec![original.clone()],
            ..Default::default()
        };
        rules.validate(&titles, &items)?;
        for invalid in [
            LevelTitleAward {
                character: owner("missing"),
                ..original.clone()
            },
            LevelTitleAward {
                character: owner("sheena"),
                ..original.clone()
            },
            LevelTitleAward {
                title: title("lloyd/missing"),
                ..original.clone()
            },
            LevelTitleAward {
                title: title("sheena/test"),
                ..original.clone()
            },
            LevelTitleAward {
                minimum: 0,
                ..original.clone()
            },
            LevelTitleAward {
                minimum: 251,
                ..original.clone()
            },
        ] {
            let mut changed = rules.clone();
            changed.levels[0] = invalid;
            assert!(changed.validate(&titles, &items).is_err());
        }
        rules.levels.push(original.clone());
        assert!(rules.validate(&titles, &items).is_err());
        rules.levels.pop();
        rules.combos.push(ComboTitleAward {
            character: owner("lloyd"),
            title: original.title,
            minimum: 10,
        });
        assert!(
            rules.validate(&titles, &items).is_err(),
            "duplicate across rule kinds"
        );
        rules.levels.clear();
        rules.validate(&titles, &items)?;
        rules.combos[0].minimum = 0;
        assert!(rules.validate(&titles, &items).is_err());
        rules.combos[0].minimum = 1;
        rules.validate(&titles, &items)?;
        Ok(())
    }
}
