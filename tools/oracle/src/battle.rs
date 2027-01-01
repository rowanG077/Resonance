//! Run the independent comparison against the same CPU simulation as the player.
mod oracle;
mod prelude {
    pub(super) use resonance_content::{Required, diagnostics::Diagnostics, observe};
    pub(super) use serde_json::json;
    pub(super) use std::{
        collections::{BTreeMap, BTreeSet},
        path::{Path, PathBuf},
        sync::Arc,
    };
}
