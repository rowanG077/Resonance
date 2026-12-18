//! Ordered title awards over the same key-based party and item rules.
use serde::{Deserialize, Serialize};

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

#[test]
fn equipment_requires_each_group_and_accepts_slot_and_item_alternatives() {
    use crate::titles::Slot;
    let item = |number| crate::items::Key::new(format!("items/item-{number}")).unwrap();
    let rule = EquipmentTitleAward {
        character: crate::characters::Key::new("characters/sheena").unwrap(),
        title: crate::titles::Key::new("titles/sheena/test").unwrap(),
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
    };
    let equipment = |values: [u8; 6]| values.map(|id| (id != 0).then(|| item(id)));
    assert!(rule.matches(&equipment([0, 0, 0, 2, 0, 3])));
    assert!(rule.matches(&equipment([0, 0, 0, 0, 2, 4])));
    assert!(!rule.matches(&equipment([2, 0, 0, 0, 0, 3])));
    assert!(!rule.matches(&equipment([0, 0, 0, 2, 0, 2])));
}
