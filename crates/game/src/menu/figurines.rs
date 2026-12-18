use super::*;
use resonance_content::figurine::Figurine;
use symphonia_constants::ServiceCue;

pub const VISIBLE: usize = 12;

#[derive(Clone, Default, serde::Serialize)]
pub struct Figurines {
    pub row: usize,
    pub first: usize,
    pub scroll: i8,
    #[serde(flatten)]
    pub view: preview::View,
}
impl Menu {
    pub fn figurines_data(&self) -> anyhow::Result<&resonance_content::figurine::FigurineBook> {
        self.figurines_data
            .as_ref()
            .context("figurines page has not been prepared")
    }

    pub(super) fn figurine_entries(&self) -> Vec<(&resonance_content::figurine::Key, &Figurine)> {
        let Some(data) = &self.figurines_data else {
            return Vec::new();
        };
        let Some(checkpoint) = &self.checkpoint else {
            return Vec::new();
        };
        let mut entries: Vec<_> = checkpoint
            .progress()
            .party
            .figurines
            .iter()
            .filter_map(|key| Some((key, data.records.get(key).ok()?)))
            .collect();
        entries.sort_by_key(|(key, record)| (record.number, *key));
        entries
    }
    pub fn figurine_records(&self) -> Vec<&Figurine> {
        self.figurine_entries()
            .into_iter()
            .map(|(_, record)| record)
            .collect()
    }
    pub fn figurine(&self) -> Option<&Figurine> {
        self.figurine_entries()
            .get(self.figurines.row)
            .map(|&(_, record)| record)
    }
    pub(super) fn step_figurines(&mut self, input: Input) -> Option<ServiceCue> {
        use MenuAction::*;
        let [up, down, page_up, page_down] =
            [Up, Down, PageUp, PageDown].map(|action| input == Some(action));
        let state = &mut self.figurines;
        state.scroll = (state.scroll + state.scroll.signum()) % 5;
        if state.view.page_fade != 0 || state.view.page_closing || state.scroll != 0 {
            return None;
        }
        if state.view.advance_model(state.row) {
            return None;
        }
        if input == Some(Cancel) {
            state.view.page_closing = true;
            return Some(ServiceCue::Cancel);
        }
        let count = self.figurine_entries().len();
        let state = &mut self.figurines;
        if count == 0 {
            return None;
        }
        let old = state.row;
        let first = state.first;
        let mut cue = ServiceCue::Navigate;
        if up {
            state.row = state.row.saturating_sub(1);
        } else if down {
            state.row = (state.row + 1).min(count - 1);
        } else if page_up && state.first > 0 {
            let first = state.first.saturating_sub(VISIBLE);
            state.row -= state.first - first;
            state.first = first;
            cue = ServiceCue::Page;
        } else if page_down && state.first + VISIBLE < count {
            state.first += VISIBLE;
            state.row = (state.row + VISIBLE).min(count - 1);
            cue = ServiceCue::Page;
        }
        state.first = state
            .first
            .min(state.row)
            .max((state.row + 1).saturating_sub(VISIBLE));
        if old == state.row {
            return None;
        }
        if cue == ServiceCue::Navigate && state.first != first {
            state.scroll = (state.first as isize - first as isize).signum() as i8;
        }
        Some(cue)
    }
}
