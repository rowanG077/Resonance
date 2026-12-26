use super::*;
use resonance_content::menu_data::{ManualChapter, ManualTopic};

impl Menu {
    pub fn manual_data(&self) -> anyhow::Result<&menu_data::TrainingManual> {
        self.manual_data
            .as_deref()
            .context("manual page has not been prepared")
    }

    pub fn learned_chapters(
        &self,
    ) -> impl Iterator<Item = (&ManualChapter, impl Iterator<Item = &ManualTopic>)> {
        let flags = self.checkpoint.as_ref().map(|c| &c.progress().event_flags);
        self.manual_data
            .iter()
            .flat_map(|data| &data.chapters)
            .filter_map(move |chapter| {
                let flags = flags?;
                let mut topics = chapter
                    .topics
                    .iter()
                    .filter(move |t| flags.contains(&t.learned_flag))
                    .peekable();
                topics.peek()?;
                Some((chapter, topics))
            })
    }

    pub fn manual_chapters(&self) -> Vec<(&ManualChapter, Vec<&ManualTopic>)> {
        self.learned_chapters()
            .map(|(chapter, topics)| (chapter, topics.collect()))
            .collect()
    }
}
