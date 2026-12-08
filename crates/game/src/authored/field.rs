use super::{Entry, PreparedEvent, Resources};
use anyhow::{Context, Result};
use resonance_content::field::document::{EntryTask, EntryWhen};
use std::sync::Arc;
use symphonia_script::compiler::SourceResolver;

#[derive(Clone)]
pub struct FieldEvent {
    on: EntryWhen,
    event: Arc<PreparedEvent>,
}
impl FieldEvent {
    pub(crate) fn program(&self) -> &symphonia_script::Program {
        self.event.program()
    }

    /// The field binding and sources belong to one admitted library snapshot.
    pub fn prepare(
        binding: &EntryTask,
        sources: &impl SourceResolver,
        resources: &mut impl Resources,
    ) -> Result<Self> {
        let event = PreparedEvent::prepare(
            sources,
            Entry {
                module: &binding.module,
                task: &binding.task,
                arguments: &binding.arguments,
            },
            resources,
        )
        .with_context(|| format!("prepare field entry {}::{}", binding.module, binding.task))?;
        Ok(Self {
            on: binding.on,
            event: Arc::new(event),
        })
    }

    pub fn for_entry(&self, kind: crate::field::EntryKind) -> Option<Arc<PreparedEvent>> {
        (self.on == EntryWhen::Entry || kind == crate::field::EntryKind::Arrival)
            .then(|| self.event.clone())
    }
}
