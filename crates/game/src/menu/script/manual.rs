//! Learned chapter names and the selected chapter's topics, in manual order.
use super::*;
use resonance_content::menu_data::{MANUAL_CHAPTERS, MANUAL_TOPICS};

const TOPIC: Type = record!("game::manual::Topic", name: TEXT, paragraphs);
const INDEX: Type = record! {
    "game::manual::Index", chapter_count, topic_count,
    chapters: Type::Array { element: &TEXT, len: MANUAL_CHAPTERS as u16 },
    topics: Type::Array { element: &TOPIC, len: MANUAL_TOPICS as u16 },
};

menu_reads! {
    manual::index(chapter) -> INDEX => |h, a, t| {
        let menu = h.page(Page::Manual)?;
        // The prepared manual validates both bounds. The index omits unlearned rows.
        let mut chapters = [-1; MANUAL_CHAPTERS];
        let mut topics = [[-1, 0]; MANUAL_TOPICS];
        let mut counts = [0, 0];
        for (i, (chapter, learned)) in menu.learned_chapters().enumerate() {
            chapters[i] = t.insert(&chapter.name)?;
            counts[0] += 1;
            if i == a[0] as usize {
                for (j, topic) in learned.enumerate() {
                    topics[j] = [t.insert(&topic.name)?, topic.paragraphs.len() as i32];
                    counts[1] += 1;
                }
            }
        }
        let fields = counts.into_iter().chain(chapters).chain(topics.into_iter().flatten());
        Ok(NativeResult::Values(fields.collect()))
    };
}
