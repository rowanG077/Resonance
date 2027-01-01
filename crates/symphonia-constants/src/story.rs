//! The story and field tables also appear in the modding guide.

/// Enumerate each field's aliases in script publication order.
pub trait SceneFlagVisitor {
    fn visit<T: crate::KnownId>(&mut self);
}

include!(concat!(env!("OUT_DIR"), "/story.rs"));
