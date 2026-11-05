//! Learned chapter names and the selected chapter's topics, in manual order.
use super::*;
use resonance_content::menu_data::{MANUAL_CHAPTERS, MANUAL_TOPICS};

const TOPIC: Type = record!("game::manual::Topic", name: TEXT, paragraphs);

menu_reads! {
    manual::index(chapter: usize) => |h, t| {
        let menu = h.page(Page::Manual)?;
        // The prepared manual validates both bounds. The index omits unlearned rows.
        let mut chapters = [-1; MANUAL_CHAPTERS];
        let mut topics = [[-1, 0]; MANUAL_TOPICS];
        let mut counts = [0, 0];
        for (i, (entry, learned)) in menu.learned_chapters().enumerate() {
            chapters[i] = t.insert(&entry.name)?;
            counts[0] += 1;
            if i == chapter {
                for (j, topic) in learned.enumerate() {
                    topics[j] = [t.insert(&topic.name)?, topic.paragraphs.len() as i32];
                    counts[1] += 1;
                }
            }
        }
    } -> Index {
        chapter_count = counts[0], topic_count = counts[1],
        chapters: [TEXT; MANUAL_CHAPTERS], topics: [TOPIC; MANUAL_TOPICS],
    };
}
