use anyhow::Result;
use resonance_content::library::Library;
use resonance_events::battle::{DefeatPolicy, Encounter, Setup};

pub fn native_formation(
    library: &Library,
    formation: u32,
    arena: u16,
    defeat: DefeatPolicy,
) -> Result<Setup> {
    Ok(Setup {
        encounter: Encounter::Formation(library.native_key(formation)?),
        arena: library.native_key(u32::from(arena))?,
        native_arena: Some(arena),
        defeat,
        route: [0; 5],
        music: None,
    })
}
