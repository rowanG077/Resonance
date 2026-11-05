//! Ordered title awards over the same key-based party and item rules.

#[symphonia_script::asset(strict, Default)]
pub struct TitleAwardRules {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub priorities: std::collections::BTreeMap<crate::titles::Key, i32>,
    pub levels: Vec<LevelTitleAward>,
    pub combos: Vec<ComboTitleAward>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub battle: Vec<BattleTitleAward>,
    pub equipment: Vec<EquipmentTitleAward>,
}
#[symphonia_script::asset]
pub struct BattleTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub order: i32,
    pub manual: bool,
    pub at_entry: bool,
    pub formation: Option<crate::battle_rules::FormationKey>,
    pub check: crate::titles::BattleCheck,
}
#[symphonia_script::asset]
pub struct LevelTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub minimum: u8,
}
#[symphonia_script::asset]
pub struct ComboTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub minimum: u16,
}
#[symphonia_script::asset]
pub struct EquipmentTitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    #[serde(default)]
    pub order: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub check_leader: bool,
    pub requirements: Vec<EquipmentRequirement>,
}
#[symphonia_script::asset]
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
        order: 0,
        check_leader: false,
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
