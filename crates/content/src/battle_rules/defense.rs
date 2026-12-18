//! The controller owns typed enemy and sound references; native slots are an adapter.
pub type DefenseSystem =
    crate::battle_defense_system::Definition<crate::battle_enemy::document::Key, crate::sound::Key>;
