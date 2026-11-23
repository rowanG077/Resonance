use super::*;
use resonance_content::monster::Monster;
use resonance_events::party::MonsterKnowledge;

pub const VISIBLE: usize = 12;
pub const DEFAULT_YAW: f32 = 330.;
pub const DEFAULT_DISTANCE: f32 = 960.;

// The preview's C-stick response removes a 15-unit dead zone from each
// signed 8-bit axis, then moves one degree/distance unit per 20 remaining units.
fn preview_step(axis: f32) -> f32 {
    let raw = (axis * 128.).clamp(-128., 127.);
    raw.signum() * (raw.abs() - 15.).max(0.) / 20.
}

#[derive(Clone, serde::Serialize)]
pub struct MonsterList {
    pub row: usize,
    pub variant: usize,
    pub listing: bool,
    pub list_row: usize,
    pub first: usize,
    pub yaw: f32,
    pub distance: f32,
    pub scroll: i8,
    #[serde(flatten)]
    pub view: preview::View,
}
impl Default for MonsterList {
    fn default() -> Self {
        Self {
            row: 0,
            variant: 0,
            listing: false,
            list_row: 0,
            first: 0,
            yaw: DEFAULT_YAW,
            distance: DEFAULT_DISTANCE,
            scroll: 0,
            view: Default::default(),
        }
    }
}
impl MonsterList {
    pub fn sample(&self, duration: u32) -> u32 {
        super::preview::animation_sample(self.view.animation_tick, duration)
    }
}
impl Menu {
    pub(super) fn monster_entries(
        &self,
    ) -> Vec<(
        &resonance_content::monster::Key,
        &Monster,
        &MonsterKnowledge,
    )> {
        let Some(book) = self
            .resources
            .as_ref()
            .and_then(|resources| resources.data.presentation.monsters.as_ref())
        else {
            return Vec::new();
        };
        let mut entries: Vec<_> = self
            .party()
            .monsters
            .iter()
            .filter(|(_, knowledge)| knowledge.seen)
            .filter_map(|(key, knowledge)| {
                let record = book.records.get(key)?;
                assert!(
                    usize::from(knowledge.variant) < record.statistics.len(),
                    "monster knowledge references an uncooked variant"
                );
                Some((key, record, knowledge))
            })
            .collect();
        entries.sort_by_key(|(key, record, _)| (record.number, *key));
        entries
    }
    pub fn monster_records(&self) -> Vec<(&Monster, &MonsterKnowledge)> {
        self.monster_entries()
            .into_iter()
            .map(|(_, record, knowledge)| (record, knowledge))
            .collect()
    }
    pub fn monster(&self) -> Option<(&Monster, &MonsterKnowledge)> {
        self.monster_records().get(self.monsters.row).copied()
    }
    pub fn displayed_monster(&self) -> Option<(&Monster, &MonsterKnowledge)> {
        self.monster_records()
            .get(self.monsters.view.model_row)
            .copied()
    }
    pub(super) fn step_monsters(
        &mut self,
        input: Input,
        preview_direction: [f32; 2],
    ) -> Option<ServiceCue> {
        use MenuAction::*;
        let [left, right, up, down, page_up, page_down] =
            [Left, Right, Up, Down, PageUp, PageDown].map(|action| input == Some(action));
        let book = &mut self.monsters;
        if book.listing {
            book.scroll = (book.scroll + book.scroll.signum()) % 5;
        }
        if book.view.page_fade != 0 || book.view.page_closing {
            return None;
        }
        if !self.monster_records().is_empty() && self.monsters.view.advance_model(self.monsters.row)
        {
            return None;
        }
        if input == Some(Details) {
            self.monsters.yaw = DEFAULT_YAW;
            self.monsters.distance = DEFAULT_DISTANCE;
        }
        let count = self.monster_records().len();
        let maximum = self
            .monster()
            .filter(|(_, k)| k.scanned)
            .map_or(0, |(_, k)| usize::from(k.variant));
        let book = &mut self.monsters;
        if input == Some(Cancel) {
            if book.listing {
                book.listing = false;
            } else {
                book.view.page_closing = true;
            }
            return Some(ServiceCue::Cancel);
        }
        if count == 0 {
            return None;
        }
        if book.listing {
            if input == Some(Confirm) {
                if book.row != book.list_row {
                    book.row = book.list_row;
                    book.variant = 0;
                }
                book.listing = false;
                return Some(ServiceCue::Confirm);
            }
            let old = book.list_row;
            let first = book.first;
            if page_up && book.first != 0 {
                let first = book.first.saturating_sub(VISIBLE);
                book.list_row -= book.first - first;
                book.first = first;
                return Some(ServiceCue::Page);
            }
            if page_down && book.first + VISIBLE < count {
                book.first += VISIBLE;
                book.list_row = (book.list_row + VISIBLE).min(count - 1);
                return Some(ServiceCue::Page);
            }
            if up {
                book.list_row = book.list_row.saturating_sub(1);
            }
            if down {
                book.list_row = (book.list_row + 1).min(count - 1);
            }
            book.first = book
                .first
                .min(book.list_row)
                .max((book.list_row + 1).saturating_sub(VISIBLE));
            if book.first != first {
                book.scroll = (book.first as isize - first as isize).signum() as i8;
            }
            return (old != book.list_row).then_some(ServiceCue::Navigate);
        }
        if input == Some(Alternate) {
            book.listing = true;
            book.list_row = book.row;
            book.first = book
                .first
                .min(book.row)
                .max((book.row + 1).saturating_sub(VISIBLE));
            return Some(ServiceCue::Navigate);
        }
        if input != Some(Details) {
            book.yaw = (book.yaw + preview_step(preview_direction[0])).rem_euclid(360.);
            book.distance = (book.distance + preview_step(preview_direction[1])).clamp(600., 1400.);
        }
        let old = (book.row, book.variant);
        let jump = if count > 10 { 10 } else { 0 };
        let shift = if left {
            -1
        } else if right {
            1
        } else if input == Some(PreviousTab) {
            -jump
        } else if input == Some(NextTab) {
            jump
        } else {
            0
        };
        if shift != 0 && count > 1 {
            book.row = (book.row as i32 + shift).rem_euclid(count as i32) as usize;
            book.variant = 0;
        } else if up {
            book.variant = book.variant.saturating_sub(1);
        } else if down {
            book.variant = (book.variant + 1).min(maximum);
        }
        (old != (book.row, book.variant)).then_some(ServiceCue::Navigate)
    }
}
