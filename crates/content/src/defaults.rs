//! Omit ordinary zero, false and empty settings from editable documents.
pub use symphonia_script::schema::is_default;

pub fn enabled() -> bool {
    true
}
pub fn is_enabled(value: &bool) -> bool {
    *value
}
