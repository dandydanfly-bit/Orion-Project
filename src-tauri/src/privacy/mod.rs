pub mod pii_redactor;
pub mod window_guard;

pub use pii_redactor::{redact_pii, RedactionReport};
pub use window_guard::{evaluate_window_privacy, ActiveWindowInfo, PrivacyVerdict};
