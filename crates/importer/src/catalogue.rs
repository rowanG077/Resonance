//! Authored joint names shared by the two native formats.
use std::{collections::BTreeMap, sync::LazyLock};

pub static JOINTS: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("model-joints.json")).expect("joint names"));
