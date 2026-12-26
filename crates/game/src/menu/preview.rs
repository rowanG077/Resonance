//! Catalogue models requested by the current display list.
use super::*;
use resonance_content::model_preview::Key as PreviewKey;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewId {
    Monster(resonance_content::monster::Key),
    Figurine(resonance_content::figurine::Key),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub id: PreviewId,
    pub model: PreviewKey,
    pub yaw: f32,
    pub distance: f32,
    pub animation_tick: u32,
    pub opacity: u8,
    pub page_fade: u8,
}
impl Preview {
    pub fn sample(&self, duration: u32) -> u32 {
        let tick = self.animation_tick;
        if tick > duration && duration > 0 {
            (tick - 1) % duration + 1
        } else {
            tick
        }
    }
}
impl Menu {
    pub fn preview(&self) -> Option<&Preview> {
        self.script_frame()?.preview.as_ref()
    }
}
