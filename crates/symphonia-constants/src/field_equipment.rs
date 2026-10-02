use crate::FieldModelId;

ids! {
    /// Generic field props that follow a playable character's equipped item.
    /// Other models on weapon joints retain their authored appearance, including
    /// scene-local props and specific story weapons. This is an opt-in list.
    /// GenisKendamaField and KratosShield use the field and alternate paths
    /// from the importer's mesh-model-aliases.json for their shared models.
    pub enum FieldEquipmentModelId: u32 {
        GenisKendamaField = FieldModelId::GenisKendamaField as u32 => "props/model-131310/field",
        ColetteChakram = FieldModelId::ColetteChakram as u32 => FieldModelId::ColetteChakram.resource_name().unwrap(),
        GenisKendama = FieldModelId::GenisKendama as u32 => FieldModelId::GenisKendama.resource_name().unwrap(),
        RaineStaff = FieldModelId::RaineStaff as u32 => FieldModelId::RaineStaff.resource_name().unwrap(),
        SheenaCard = FieldModelId::SheenaCard as u32 => FieldModelId::SheenaCard.resource_name().unwrap(),
        SheenaSecondCard = FieldModelId::SheenaSecondCard as u32 => FieldModelId::SheenaSecondCard.resource_name().unwrap(),
        ZelosSword = FieldModelId::ZelosSword as u32 => FieldModelId::ZelosSword.resource_name().unwrap(),
        ZelosShield = FieldModelId::ZelosShield as u32 => FieldModelId::ZelosShield.resource_name().unwrap(),
        PreseaAxe = FieldModelId::PreseaAxe as u32 => FieldModelId::PreseaAxe.resource_name().unwrap(),
        RegalGreave = FieldModelId::RegalGreave as u32 => FieldModelId::RegalGreave.resource_name().unwrap(),
        RegalSecondGreave = FieldModelId::RegalSecondGreave as u32 => FieldModelId::RegalSecondGreave.resource_name().unwrap(),
        LloydSword = FieldModelId::LloydSword as u32 => FieldModelId::LloydSword.resource_name().unwrap(),
        LloydSecondSword = FieldModelId::LloydSecondSword as u32 => FieldModelId::LloydSecondSword.resource_name().unwrap(),
        KratosSword = FieldModelId::KratosSword as u32 => FieldModelId::KratosSword.resource_name().unwrap(),
        KratosShield = FieldModelId::KratosShield as u32 => "props/model-131315/alternate",
    }
}

// Script native2B/2D selectors differ from the six fields' physical save order:
// selectors3/4 are accessories; selector5 is the shield/gauntlet/bracelet slot.
ids! {
    #[index_base(0)]
    pub enum EquipmentSlot: u8 {
        Weapon = 0, Body = 1, Head = 2, Accessory1 = 3, Accessory2 = 4, Arm = 5,
    }
}
