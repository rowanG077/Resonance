//! Ordered title awards over the same key-based party and item rules.

pub type TitleAwardRules = Vec<TitleAward>;

#[symphonia_script::asset]
pub struct TitleAward {
    pub character: crate::characters::Key,
    pub title: crate::titles::Key,
    pub priority: Option<i32>,
    pub award: crate::titles::Award,
}

impl TitleAward {
    /// Levels precede combos, then equipment and battle checks interleave.
    /// Equipment wins equal order. A stable sort preserves catalogue ties.
    pub fn notice_order(&self) -> (u8, i32, bool) {
        use crate::titles::Condition::*;
        let (phase, battle) = match self.award.condition {
            Level { .. } => (0, false),
            Combo { .. } => (1, false),
            Equipment { .. } => (2, false),
            Battle { .. } => (2, true),
        };
        (phase, self.award.order, battle)
    }
}
#[symphonia_script::asset]
pub struct EquipmentRequirement {
    pub slots: Vec<crate::titles::Slot>,
    pub items: Vec<crate::items::Key>,
}
pub fn equipment_matches(
    requirements: &[EquipmentRequirement],
    equipment: &[Option<crate::items::Key>; 6],
) -> bool {
    requirements.iter().all(|requirement| {
        requirement.slots.iter().any(|slot| {
            equipment
                .get(*slot as usize)
                .and_then(Option::as_ref)
                .is_some_and(|item| requirement.items.contains(item))
        })
    })
}

#[test]
fn equipment_requires_each_group_and_accepts_slot_and_item_alternatives() {
    use crate::titles::Slot;
    let item = |number| crate::items::Key::new(format!("items/item-{number}")).unwrap();
    let requirements = [
        EquipmentRequirement {
            slots: vec![Slot::Accessory1, Slot::Accessory2],
            items: vec![item(2)],
        },
        EquipmentRequirement {
            slots: vec![Slot::Arm],
            items: vec![item(3), item(4)],
        },
    ];
    let matches = |values: [u8; 6]| {
        equipment_matches(&requirements, &values.map(|id| (id != 0).then(|| item(id))))
    };
    assert!(matches([0, 0, 0, 2, 0, 3]));
    assert!(matches([0, 0, 0, 0, 2, 4]));
    assert!(!matches([2, 0, 0, 0, 0, 3]));
    assert!(!matches([0, 0, 0, 2, 0, 2]));
}
