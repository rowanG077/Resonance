//! Spoiler-free events for the interactive importer. Detailed diagnostics stay on stderr.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportProgress {
    Cooking { stage: usize, total: usize },
    Publishing,
    Finished,
}
