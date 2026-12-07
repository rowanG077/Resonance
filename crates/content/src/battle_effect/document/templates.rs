//! Validate local template names at the authoring boundary.
use anyhow::Result;
use std::collections::BTreeSet;

pub(super) fn validate(names: &[String], count: usize) -> Result<()> {
    requirements!("invalid effect template names" => names.len() == count, count <= 256);
    let mut seen = BTreeSet::new();
    for name in names {
        requirements!("empty or duplicate effect template name" =>
            !name.is_empty(), name.len() <= 128, !name.chars().any(char::is_control),
            seen.insert(name)
        );
    }
    Ok(())
}

/// Runtime callers request this shared recipe directly, outside effect programs.
pub const STUN_BIRD: &str = "stun-bird";
